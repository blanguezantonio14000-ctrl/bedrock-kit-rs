//! 可观测导出层（可选 `observability` feature）：Prometheus 文本格式 / 链路追踪上下文。

pub mod prometheus;
pub mod trace;

pub use prometheus::{render_prometheus, CounterVec, GaugeVec};
pub use trace::{TraceContext, TraceId};
