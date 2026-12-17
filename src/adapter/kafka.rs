//! Kafka 事件分发适配（可选 `adapter-kafka` feature）。
//!
//! 采用 Kafka **文本协议的最小实现**：通过 TCP 发送 Produce 请求较复杂，
//! 本版提供「事件信封 + 主题路由 + 序列化」的纯逻辑适配，以及可插拔的
//! `EventPublisher` trait。真实 broker 连接由调用方实现 trait（如用 rdkafka），
//! 保持核心轻量、避免引入重量级 C 依赖。

use async_trait::async_trait;
use std::sync::{Arc, Mutex};

/// 事件信封：主题 + key + payload。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventEnvelope {
    /// 主题。
    pub topic: String,
    /// 分区键（可选）。
    pub key: Option<String>,
    /// 载荷（原样字符串）。
    pub payload: String,
}

impl EventEnvelope {
    /// 构造事件。
    pub fn new(topic: impl Into<String>, key: Option<String>, payload: impl Into<String>) -> Self {
        Self {
            topic: topic.into(),
            key,
            payload: payload.into(),
        }
    }
}

/// 事件发布器契约（适配层出口）。
#[async_trait]
pub trait EventPublisher: Send + Sync {
    /// 发布一个事件，成功返回 true。
    async fn publish(&self, event: &EventEnvelope) -> Result<bool, String>;
    /// 批量发布。
    async fn publish_batch(&self, events: &[EventEnvelope]) -> Result<usize, String> {
        let mut n = 0;
        for e in events {
            if self.publish(e).await? {
                n += 1;
            }
        }
        Ok(n)
    }
}

/// 内存版发布器（测试/本地用），记录已发布事件。
#[derive(Debug, Default, Clone)]
pub struct InMemoryPublisher {
    events: Arc<Mutex<Vec<EventEnvelope>>>,
}

impl InMemoryPublisher {
    /// 新建。
    pub fn new() -> Self {
        Self::default()
    }

    /// 已发布事件快照。
    pub fn published(&self) -> Vec<EventEnvelope> {
        self.events.lock().unwrap().clone()
    }
}

#[async_trait]
impl EventPublisher for InMemoryPublisher {
    async fn publish(&self, event: &EventEnvelope) -> Result<bool, String> {
        if event.topic.is_empty() {
            return Ok(false);
        }
        self.events.lock().unwrap().push(event.clone());
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publish_and_batch() {
        let p = InMemoryPublisher::new();
        let e1 = EventEnvelope::new("orders", Some("k1".into()), "{\"id\":1}");
        assert!(p.publish(&e1).await.unwrap());
        let batch = vec![
            EventEnvelope::new("orders", None, "a"),
            EventEnvelope::new("", None, "invalid"), // 空主题被拒
        ];
        assert_eq!(1, p.publish_batch(&batch).await.unwrap());
        assert_eq!(2, p.published().len());
    }
}
