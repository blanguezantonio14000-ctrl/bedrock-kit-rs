//! 适配层（可选 feature）：按需要接入外部基础设施，不作为强制依赖。
//!
//! 对应架构图「适配层 Adapters」：PostgreSQL / Redis / Kafka / ES / Prometheus / MinIO。
//! 本版实现 Postgres 任务队列与 Redis 存储；其余留待后续。

#[cfg(feature = "adapter-postgres")]
pub mod postgres;
#[cfg(feature = "adapter-redis")]
pub mod redis_store;
#[cfg(feature = "adapter-kafka")]
pub mod kafka;
#[cfg(feature = "adapter-es")]
pub mod elasticsearch;
#[cfg(feature = "adapter-minio")]
pub mod minio;
