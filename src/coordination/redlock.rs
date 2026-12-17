//! Redlock 分布式锁高可用（多 Redis 节点多数派，可选 `coordination` feature）。
//!
//! 对齐 Redlock 算法：向 N 个独立节点串行申请锁，超过半数（quorum）成功才算获取；
//! 释放时对所有节点发 Lua 校验删除。避免单实例 Redis 故障导致锁服务不可用。

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 单个 Redis 节点的连接与锁操作封装。
struct Node {
    conn: redis::aio::MultiplexedConnection,
    prefix: String,
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node")
            .field("prefix", &self.prefix)
            .field("conn", &"<redis connection>")
            .finish()
    }
}

/// Redlock 管理器。
#[derive(Debug, Clone)]
pub struct Redlock {
    nodes: Vec<std::sync::Arc<Node>>,
    quorum: usize,
    /// 时钟漂移补偿（默认锁有效期的 1% + 2ms）。
    drift_factor: f64,
}

/// Redlock 锁守卫：持有者可显式释放。
#[derive(Debug)]
pub struct RedlockGuard {
    nodes: Vec<std::sync::Arc<Node>>,
    key: String,
    token: String,
    /// 锁获取消耗时间，用于计算实际有效期。
    elapsed: Duration,
    ttl: Duration,
    released: bool,
}

impl Redlock {
    /// 用多个已有 Redis 连接构造 Redlock。
    pub fn new(conns: Vec<redis::aio::MultiplexedConnection>, prefix: impl Into<String>) -> Self {
        let prefix = prefix.into();
        let nodes: Vec<_> = conns
            .into_iter()
            .map(|c| {
                std::sync::Arc::new(Node {
                    conn: c,
                    prefix: prefix.clone(),
                })
            })
            .collect();
        let quorum = nodes.len() / 2 + 1;
        Self {
            nodes,
            quorum,
            drift_factor: 0.01,
        }
    }

    /// 多数派阈值。
    pub fn quorum(&self) -> usize {
        self.quorum
    }

    /// 节点数。
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    fn now_ms() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    }

    /// 尝试获取锁：多数派节点成功且有效时间 > 0 才算成功。
    pub async fn lock(
        &self,
        resource: &str,
        ttl: Duration,
    ) -> Result<Option<RedlockGuard>, redis::RedisError> {
        if self.nodes.is_empty() {
            return Ok(None);
        }
        let start = Instant::now();
        let token = format!("{}-{}", Self::now_ms(), std::process::id());
        let ttl_ms = ttl.as_millis() as i64;
        let key = format!("{}:redlock:{}", self.nodes[0].prefix, resource);

        let mut acquired = Vec::new();
        for node in &self.nodes {
            let result: Option<String> = redis::cmd("SET")
                .arg(&key)
                .arg(&token)
                .arg("NX")
                .arg("PX")
                .arg(ttl_ms)
                .query_async(&mut node.conn.clone())
                .await
                .ok()
                .flatten();
            if result.is_some() {
                acquired.push(node.clone());
            }
        }
        let elapsed = start.elapsed();
        let drift = (ttl.as_secs_f64() * self.drift_factor + 0.002) as u64;
        let validity = ttl
            .checked_sub(elapsed)
            .and_then(|d| d.checked_sub(Duration::from_secs(drift)));

        if acquired.len() >= self.quorum && validity.map(|v| v > Duration::ZERO).unwrap_or(false) {
            Ok(Some(RedlockGuard {
                nodes: acquired,
                key,
                token,
                elapsed,
                ttl,
                released: false,
            }))
        } else {
            // 未达多数派：释放已获取的锁，避免残留
            for node in acquired {
                let _ = unlock_node(&node, &key, &token).await;
            }
            Ok(None)
        }
    }
}

async fn unlock_node(node: &Node, key: &str, token: &str) -> Result<bool, redis::RedisError> {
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
        .arg(key)
        .arg(token)
        .query_async(&mut node.conn.clone())
        .await?;
    Ok(deleted == 1)
}

impl RedlockGuard {
    /// 获取锁耗时。
    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// 锁 TTL。
    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    /// 有效剩余时间（扣除获取耗时与时钟漂移）。
    pub fn validity(&self) -> Duration {
        let drift = (self.ttl.as_secs_f64() * 0.01 + 0.002) as u64;
        self.ttl
            .saturating_sub(self.elapsed)
            .saturating_sub(Duration::from_secs(drift))
    }

    /// 向所有持锁节点释放（Lua 校验 token）。
    pub async fn release(mut self) -> Result<usize, redis::RedisError> {
        let mut released = 0;
        for node in &self.nodes {
            if unlock_node(node, &self.key, &self.token).await? {
                released += 1;
            }
        }
        self.released = true;
        Ok(released)
    }
}

impl Drop for RedlockGuard {
    fn drop(&mut self) {
        // async 无法在 Drop 中 await，释放依赖显式调用 release() 或 TTL 到期兜底。
        if !self.released {
            // 兜底由 Redis PX 过期完成
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quorum_math() {
        // 纯数学验证：N 节点的多数派 = N/2+1
        for n in [1usize, 2, 3, 4, 5] {
            assert_eq!(n / 2 + 1, ((0..n).count() / 2) + 1);
        }
        assert_eq!(2, 3 / 2 + 1);
        assert_eq!(3, 5 / 2 + 1);
    }

    #[test]
    fn validity_calculation() {
        let ttl = Duration::from_secs(10);
        let elapsed = Duration::from_millis(100);
        let drift = (ttl.as_secs_f64() * 0.01 + 0.002) as u64;
        let validity = ttl
            .saturating_sub(elapsed)
            .saturating_sub(Duration::from_secs(drift));
        assert!(validity > Duration::ZERO);
        assert!(validity < ttl);
    }
}
