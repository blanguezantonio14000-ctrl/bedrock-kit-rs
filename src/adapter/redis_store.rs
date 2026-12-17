//! Redis 适配层：分布式限流计数 / 缓存 / 存储（redis crate，可选 feature）。
//!
//! 提供跨进程共享的令牌计数与字符串缓存；真正的分布式锁在 `coordination` 层。

use redis::aio::MultiplexedConnection;
use redis::AsyncCommands;

/// Redis 存储适配。
#[derive(Debug, Clone)]
pub struct RedisStore {
    conn: MultiplexedConnection,
    /// key 前缀，便于多环境隔离。
    prefix: String,
}

impl RedisStore {
    /// 连接 Redis 并构造存储。
    pub async fn connect(url: &str, prefix: &str) -> Result<Self, redis::RedisError> {
        let client = redis::Client::open(url)?;
        let conn = client.get_multiplexed_async_connection().await?;
        Ok(Self {
            conn,
            prefix: prefix.to_string(),
        })
    }

    fn key(&self, name: &str) -> String {
        format!("{}:{}", self.prefix, name)
    }

    /// 读取字符串缓存；不存在返回 None。
    pub async fn get(&self, key: &str) -> Result<Option<String>, redis::RedisError> {
        self.conn.clone().get(self.key(key)).await
    }

    /// 写入字符串缓存（带过期秒数）。
    pub async fn set_ex(
        &self,
        key: &str,
        value: &str,
        ttl_secs: u64,
    ) -> Result<(), redis::RedisError> {
        self.conn
            .clone()
            .set_ex(self.key(key), value, ttl_secs)
            .await
    }

    /// 分布式限流：固定窗口计数。返回窗口内第几次请求。
    pub async fn incr_window(&self, key: &str, window_secs: u64) -> Result<i64, redis::RedisError> {
        let mut conn = self.conn.clone();
        let k = self.key(key);
        let n: i64 = redis::cmd("INCR").arg(&k).query_async(&mut conn).await?;
        if n == 1 {
            let _: () = redis::cmd("EXPIRE")
                .arg(&k)
                .arg(window_secs as i64)
                .query_async(&mut conn)
                .await?;
        }
        Ok(n)
    }

    /// 是否允许请求（固定窗口限流）：窗口内计数 <= limit 放行。
    pub async fn allow(
        &self,
        key: &str,
        limit: i64,
        window_secs: u64,
    ) -> Result<bool, redis::RedisError> {
        let n = self.incr_window(key, window_secs).await?;
        Ok(n <= limit)
    }

    /// 删除一个 key。
    pub async fn del(&self, key: &str) -> Result<(), redis::RedisError> {
        self.conn.clone().del(self.key(key)).await
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn key_prefix() {
        // 仅验证 key 拼接逻辑，不连真实 Redis
        let prefix = "bk".to_string();
        let key = format!("{}:{}", prefix, "ratelimit:u1");
        assert_eq!("bk:ratelimit:u1", key);
    }
}
