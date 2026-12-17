//! 分布式协调层（可选 `coordination` feature）：分布式锁 / 租约管理 / 任务分发。
//!
//! 对应架构图「分布式协调（可选）」：分布式锁与租约管理、任务分发与状态同步、多实例协同。
//! 基于 Redis 实现跨进程互斥与租约；状态同步提供轻量抽象。

pub mod dispatch;
pub mod lock;
pub mod redlock;

pub use lock::{DistributedLock, LockGuard};
pub use redlock::{Redlock, RedlockGuard};
