//! 轻量运行时地基（可选 `runtime` feature，零外部依赖）。
//!
//! 对应架构图中的四个核心层，取"可嵌入、可裁剪"的最小实现：
//! - [`rate_limit`]：全局 / 租户限流（令牌桶）+ 并发配额 + 背压；
//! - [`concurrency`]：有界 Worker 池、任务取消信号、优先级队列；
//! - [`memory`]：内存预算 / 水位 / 大任务分片 / 资源隔离；
//! - [`metrics`]：指标计数、审计日志、异常告警（轻量版）。
//!
//! 设计取向：这些是**地基能力**，不含 HTTP/gRPC/WebSocket 传输层，也不绑定
//! Redis/Kafka/PG 等适配器——传输与外部适配留给上层，保持本层可单独嵌入。

pub mod concurrency;
pub mod memory;
pub mod metrics;
pub mod rate_limit;
