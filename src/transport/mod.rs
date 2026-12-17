//! 流量接入层：HTTP/HTTPS + WebSocket（可选 `transport` feature，基于 axum）。
//!
//! 对应架构图「流量接入」：HTTP/HTTPS、gRPC、WebSocket、多租户接入。
//! 本版实现 HTTP/HTTPS + WebSocket；gRPC 因环境缺 protoc 留待后续。
//!
//! 中间件链：租户上下文提取 → 签名校验（sign）→ nonce 防重放 → 访问控制 → 防注入 → 限流。

pub mod http;

pub use http::{build_router, AppState, ServeConfig};
