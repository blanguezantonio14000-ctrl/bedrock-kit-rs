//! 可观测 OTel 层（可选 `otel` feature）：trace 传播中间件 + OTLP HTTP 导出。

pub mod exporter;
pub mod propagation;

pub use exporter::OtlpExporter;
pub use propagation::{extract_context, trace_middleware};
