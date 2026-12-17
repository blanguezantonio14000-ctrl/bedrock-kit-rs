//! 可观测 OTel 层（可选 `otel` feature）：trace 传播中间件 + OTLP HTTP 导出。

pub mod propagation;
pub mod exporter;

pub use propagation::{extract_context, trace_middleware};
pub use exporter::OtlpExporter;
