//! PostgreSQL 任务队列适配（sqlx），实现核心层 `TaskQueueStore` trait。
//!
//! SQL 语义与第一版 Java `JdbcTaskQueueStore` / `task_queue_mysql.sql` 一致：
//! biz_key 唯一幂等、lease CAS 抢占、指数退避、死信。表名构造时做标识符白名单校验。

use crate::queue::{Status, Task};
use async_trait::async_trait;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};

/// 异步任务队列存储契约（适配层版，语义对齐核心层 `TaskQueueStore`，但为 async）。
///
/// 核心 `TaskQueueStore` 是同步 trait 以保持零依赖；DB I/O 天然异步，
/// 故适配层定义此 async 版，方法语义与核心 trait 一致。
#[async_trait]
pub trait AsyncTaskQueueStore: Send + Sync {
    /// 幂等入队：同 biz_key 返回已存在 id。
    async fn enqueue(&self, biz_key: &str, task_type: &str, payload: &str, max_attempt: i32)
        -> i64;
    /// 领取一个可执行任务。
    async fn claim_one(&self, worker_id: &str, lease_seconds: i64, limit: usize) -> Option<i64>;
    /// 回收过期租约，返回条数。
    async fn recover_expired(&self, limit: usize) -> usize;
    /// 按 id 读任务。
    async fn get(&self, task_id: i64) -> Option<Task>;
    /// 按 id + owner 读任务。
    async fn get_for_owner(&self, task_id: i64, worker_id: &str) -> Option<Task>;
    /// 标记成功。
    async fn succeed(&self, task_id: i64, worker_id: &str, result: &str);
    /// 标记失败（退避/死信）。
    async fn fail(&self, task_id: i64, worker_id: &str, error: &str);
}

/// Postgres 任务队列存储。
#[derive(Debug, Clone)]
pub struct PgTaskQueueStore {
    pool: PgPool,
    table: String,
    backoff_cap_seconds: i64,
}

impl PgTaskQueueStore {
    /// 连接池方式构造。
    pub async fn connect(
        url: &str,
        table: &str,
        backoff_cap_seconds: i64,
    ) -> Result<Self, sqlx::Error> {
        if !is_ident(table) {
            return Err(sqlx::Error::Configuration(
                format!("表名不是合法 SQL 标识符: {}", table).into(),
            ));
        }
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .connect(url)
            .await?;
        Ok(Self {
            pool,
            table: table.to_string(),
            backoff_cap_seconds: backoff_cap_seconds.max(0),
        })
    }

    /// 用已有连接池构造（便于与应用共享池）。
    pub fn new(pool: PgPool, table: &str, backoff_cap_seconds: i64) -> Result<Self, String> {
        if !is_ident(table) {
            return Err(format!("表名不是合法 SQL 标识符: {}", table));
        }
        Ok(Self {
            pool,
            table: table.to_string(),
            backoff_cap_seconds: backoff_cap_seconds.max(0),
        })
    }

    /// 执行建表 DDL（幂等，对应架构图适配层可自动初始化）。
    pub async fn init_schema(&self) -> Result<(), sqlx::Error> {
        let sql = format!(
            "CREATE TABLE IF NOT EXISTS {} (
               id BIGSERIAL PRIMARY KEY,
               biz_key VARCHAR(128) NOT NULL UNIQUE,
               task_type VARCHAR(48) NOT NULL,
               payload TEXT NOT NULL,
               status VARCHAR(16) NOT NULL DEFAULT 'PENDING',
               attempt INT NOT NULL DEFAULT 0,
               max_attempt INT NOT NULL DEFAULT 5,
               lease_owner VARCHAR(64),
               lease_until TIMESTAMPTZ,
               next_retry_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
               last_error VARCHAR(512),
               result TEXT,
               create_time TIMESTAMPTZ NOT NULL DEFAULT NOW(),
               update_time TIMESTAMPTZ NOT NULL DEFAULT NOW()
             );
             CREATE INDEX IF NOT EXISTS idx_claim_{} ON {} (status, next_retry_at, lease_until);",
            self.table, self.table, self.table
        );
        sqlx::raw_sql(&sql).execute(&self.pool).await?;
        Ok(())
    }

    /// 暴露底层池，便于调用方复用。
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

fn is_ident(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    it.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn parse_status(s: &str) -> Status {
    match s {
        "RUNNING" => Status::Running,
        "SUCCEEDED" => Status::Succeeded,
        "DEAD" => Status::Dead,
        _ => Status::Pending,
    }
}

#[async_trait]
impl AsyncTaskQueueStore for PgTaskQueueStore {
    async fn enqueue(
        &self,
        biz_key: &str,
        task_type: &str,
        payload: &str,
        max_attempt: i32,
    ) -> i64 {
        let sql = format!(
            "INSERT INTO {} (biz_key, task_type, payload, max_attempt)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (biz_key) DO UPDATE SET biz_key = EXCLUDED.biz_key
             RETURNING id",
            self.table
        );
        let row: (i64,) = sqlx::query_as(&sql)
            .bind(biz_key)
            .bind(task_type)
            .bind(payload)
            .bind(if max_attempt > 0 {
                max_attempt
            } else {
                crate::queue::DEFAULT_MAX_ATTEMPT
            })
            .fetch_one(&self.pool)
            .await
            .expect("入队失败");
        row.0
    }

    async fn claim_one(&self, worker_id: &str, lease_seconds: i64, limit: usize) -> Option<i64> {
        if worker_id.is_empty() || limit == 0 {
            return None;
        }
        let sql = format!(
            "UPDATE {} SET status='RUNNING', lease_owner=$1,
                    lease_until=NOW() + ($2 || ' seconds')::interval, update_time=NOW()
             WHERE id = (
               SELECT id FROM {} WHERE status='PENDING' AND next_retry_at <= NOW()
                 AND (lease_until IS NULL OR lease_until <= NOW())
               ORDER BY next_retry_at, id LIMIT $3 FOR UPDATE SKIP LOCKED
             )
             RETURNING id",
            self.table, self.table
        );
        let row: Option<(i64,)> = sqlx::query_as(&sql)
            .bind(worker_id)
            .bind(lease_seconds.to_string())
            .bind(limit.min(100) as i64)
            .fetch_optional(&self.pool)
            .await
            .expect("领取任务失败");
        row.map(|r| r.0)
    }

    async fn recover_expired(&self, limit: usize) -> usize {
        let sql = format!(
            "UPDATE {} SET status='PENDING', lease_owner=NULL, lease_until=NULL, update_time=NOW()
             WHERE id IN (
               SELECT id FROM {} WHERE status='RUNNING' AND lease_until < NOW()
               ORDER BY lease_until, id LIMIT $1
             )",
            self.table, self.table
        );
        let res = sqlx::query(&sql)
            .bind(limit.min(1000) as i64)
            .execute(&self.pool)
            .await
            .expect("回收租约失败");
        res.rows_affected() as usize
    }

    async fn get(&self, task_id: i64) -> Option<Task> {
        let sql = format!("SELECT * FROM {} WHERE id = $1", self.table);
        let row = sqlx::query(&sql)
            .bind(task_id)
            .fetch_optional(&self.pool)
            .await
            .expect("读取任务失败")?;
        Some(row_to_task(row))
    }

    async fn get_for_owner(&self, task_id: i64, worker_id: &str) -> Option<Task> {
        if worker_id.is_empty() {
            return None;
        }
        let sql = format!(
            "SELECT * FROM {} WHERE id=$1 AND lease_owner=$2 AND status='RUNNING'",
            self.table
        );
        let row = sqlx::query(&sql)
            .bind(task_id)
            .bind(worker_id)
            .fetch_optional(&self.pool)
            .await
            .expect("读取租约任务失败")?;
        Some(row_to_task(row))
    }

    async fn succeed(&self, task_id: i64, worker_id: &str, result: &str) {
        let sql = format!(
            "UPDATE {} SET status='SUCCEEDED', result=$1, lease_owner=NULL, lease_until=NULL, update_time=NOW()
             WHERE id=$2 AND lease_owner=$3 AND status='RUNNING'",
            self.table
        );
        sqlx::query(&sql)
            .bind(result)
            .bind(task_id)
            .bind(worker_id)
            .execute(&self.pool)
            .await
            .expect("标记成功失败");
    }

    async fn fail(&self, task_id: i64, worker_id: &str, error: &str) {
        let safe = crate::queue::safe_error(Some(error));
        let now = chrono_now();
        // 先取任务当前 attempt / max_attempt（须仍在本 worker 租约内）
        let sql = format!(
            "SELECT attempt, max_attempt FROM {} WHERE id=$1 AND lease_owner=$2 AND status='RUNNING'",
            self.table
        );
        let row: Option<(i32, i32)> = sqlx::query_as(&sql)
            .bind(task_id)
            .bind(worker_id)
            .fetch_optional(&self.pool)
            .await
            .expect("读取失败任务失败");
        let Some((attempt, max_attempt)) = row else {
            return;
        };
        let next = attempt + 1;
        if crate::queue::should_dead_letter(next, max_attempt) {
            let dead = format!(
                "UPDATE {} SET status='DEAD', attempt=$1, last_error=$2, lease_owner=NULL, lease_until=NULL, update_time=NOW() WHERE id=$3",
                self.table
            );
            sqlx::query(&dead)
                .bind(next)
                .bind(&safe)
                .bind(task_id)
                .execute(&self.pool)
                .await
                .expect("转死信失败");
        } else {
            let backoff = crate::queue::backoff_seconds(next, self.backoff_cap_seconds);
            let retry = chrono::DateTime::from_timestamp(now + backoff, 0).unwrap_or_default();
            let upd = format!(
                "UPDATE {} SET status='PENDING', attempt=$1, last_error=$2, next_retry_at=$3, lease_owner=NULL, lease_until=NULL, update_time=NOW() WHERE id=$4",
                self.table
            );
            sqlx::query(&upd)
                .bind(next)
                .bind(&safe)
                .bind(retry)
                .bind(task_id)
                .execute(&self.pool)
                .await
                .expect("退避重试失败");
        }
    }
}

fn chrono_now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn row_to_task(row: sqlx::postgres::PgRow) -> Task {
    let lease_until: Option<chrono::DateTime<chrono::Utc>> = row.get("lease_until");
    let next_retry_at: chrono::DateTime<chrono::Utc> = row.get("next_retry_at");
    Task {
        id: row.get("id"),
        biz_key: row.get("biz_key"),
        task_type: row.get("task_type"),
        payload: row.get("payload"),
        status: parse_status(row.get("status")),
        attempt: row.get("attempt"),
        max_attempt: row.get("max_attempt"),
        lease_owner: row.get("lease_owner"),
        lease_until: lease_until.map(|t| t.timestamp()),
        next_retry_at: next_retry_at.timestamp(),
        last_error: row.get("last_error"),
        result: row.get("result"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_validation() {
        assert!(is_ident("task_queue"));
        assert!(is_ident("_t1"));
        assert!(!is_ident("task queue"));
        assert!(!is_ident("1task"));
        assert!(!is_ident("task;drop"));
    }
}
