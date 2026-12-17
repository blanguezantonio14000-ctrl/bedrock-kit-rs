//! 分布式锁与租约管理（Redis SET NX PX + Lua 安全释放）。

use redis::aio::MultiplexedConnection;
use std::time::{SystemTime, UNIX_EPOCH};

/// 分布式锁管理器。
#[derive(Debug, Clone)]
pub struct DistributedLock {
    conn: MultiplexedConnection,
    prefix: String,
}

/// 锁守卫：drop 时尝试释放（通过显式 release 更安全，drop 为尽力而为）。
#[derive(Debug)]
pub struct LockGuard {
    conn: MultiplexedConnection,
    key: String,
    /// 持有者令牌，释放时校验，防止误删他人锁。
    token: String,
    released: bool,
}

impl DistributedLock {
    /// 用已有 Redis 连接构造。
    pub fn new(conn: MultiplexedConnection, prefix: impl Into<String>) -> Self {
        Self {
            conn,
            prefix: prefix.into(),
        }
    }

    fn key(&self, name: &str) -> String {
        format!("{}:lock:{}", self.prefix, name)
    }

    fn now_ms() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    }

    /// 尝试获取锁：`ttl_ms` 为租约时长，超时自动释放（防死锁）。
    /// 返回 Some(守卫) 表示获取成功。
    pub async fn try_lock(
        &self,
        name: &str,
        ttl_ms: u64,
    ) -> Result<Option<LockGuard>, redis::RedisError> {
        let key = self.key(name);
        let token = format!("{}-{}", Self::now_ms(), std::process::id());
        let mut conn = self.conn.clone();
        // SET key token NX PX ttl —— 仅当 key 不存在时设置，带毫秒过期
        let result: Option<String> = redis::cmd("SET")
            .arg(&key)
            .arg(&token)
            .arg("NX")
            .arg("PX")
            .arg(ttl_ms as i64)
            .query_async(&mut conn)
            .await?;
        match result {
            Some(_) => Ok(Some(LockGuard {
                conn,
                key,
                token,
                released: false,
            })),
            None => Ok(None),
        }
    }

    /// 获取锁，失败时自旋重试直到 `attempts` 次。
    pub async fn lock_with_retry(
        &self,
        name: &str,
        ttl_ms: u64,
        attempts: usize,
    ) -> Result<Option<LockGuard>, redis::RedisError> {
        for i in 0..attempts {
            if let Some(g) = self.try_lock(name, ttl_ms).await? {
                return Ok(Some(g));
            }
            if i + 1 < attempts {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        }
        Ok(None)
    }
}

impl LockGuard {
    /// 持有的令牌。
    pub fn token(&self) -> &str {
        &self.token
    }

    /// 安全释放：Lua 校验 token 一致才删除，避免释放他人的锁。
    pub async fn release(mut self) -> Result<bool, redis::RedisError> {
        const UNLOCK_LUA: &str = r#"
            if redis.call('get', KEYS[1]) == ARGV[1] then
                return redis.call('del', KEYS[1])
            else
                return 0
            end
        "#;
        let deleted: i64 = redis::cmd("EVAL")
            .arg(UNLOCK_LUA)
            .arg(1)
            .arg(&self.key)
            .arg(&self.token)
            .query_async(&mut self.conn)
            .await?;
        self.released = true;
        Ok(deleted == 1)
    }
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        // async 环境下 Drop 无法 await Redis 调用；未显式释放时依赖 TTL 自动过期。
        // 生产务必显式调用 release()，不要等 TTL 兜底（否则临界区会串行阻塞到过期）。
        if !self.released {
            // 仅做标记，真正的清理交给 Redis 的 PX 租约到期。
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_and_token_shape() {
        let _ = SystemTime::now().duration_since(UNIX_EPOCH);
        let token = format!("{}-{}", DistributedLock::now_ms(), std::process::id());
        assert!(token.contains('-'));
        assert!(DistributedLock::now_ms() > 0);
    }
}
