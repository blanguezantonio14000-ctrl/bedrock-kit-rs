//! # bedrock-kit-rs
//!
//! 零核心依赖的通用基础设施组件集（Rust 版）+ 第二版可选运行时/传输/适配/协调层。
//!
//! ## 分层与裁剪
//!
//! - **核心层**（`default` + `runtime` + `security`）：零外部依赖，纯 std 手写。
//!   - `default`：从 Java/TS 保真移植的 5 个纯函数组件；
//!   - `runtime`：流量治理 / 并发 / 内存 / 指标地基；
//!   - `security`：租户隔离 / 访问控制 / 防注入 / nonce 防重放。
//! - **可选层**（第二版，重依赖全部 optional，按需开启）：
//!   - `transport`：HTTP/HTTPS + WebSocket 接入与中间件（axum）；
//!   - `adapter-postgres`：Postgres 任务队列（sqlx）；
//!   - `adapter-redis`：Redis 限流 / 存储；
//!   - `coordination`：分布式锁 / 租约 / 任务分发；
//!   - `observability`：Prometheus 文本导出 / 链路追踪上下文。
//!
//! 关键承诺：`default` / `runtime` / `security` 组合下 `cargo tree` 仍只有自身一个节点。
//! 重依赖只在显式开启对应 feature 时才进入依赖图。
//!
//! ```toml
//! bedrock-kit-rs = "0.2"                                  # 核心，零依赖
//! bedrock-kit-rs = { version = "0.2", features = ["v2"] } # 第二版全量
//! ```
//!
//! ## 边界
//!
//! 只提供无业务语义的通用能力；所有业务判断（相似度多少算违规、切屏几次如何处置、
//! 密钥如何注入）由调用方决定。脱敏是"减少直接标识"而非匿名化保证。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "mask")]
pub mod mask;
#[cfg(feature = "proctor")]
pub mod proctor;
#[cfg(feature = "queue")]
pub mod queue;
#[cfg(feature = "runtime")]
pub mod runtime;
#[cfg(feature = "sign")]
pub mod sign;
#[cfg(feature = "similarity")]
pub mod similarity;

// ---- 第二版新增 ----
/// 适配层（Postgres / Redis / Kafka / ES / MinIO）。
#[cfg(any(
    feature = "adapter-postgres",
    feature = "adapter-redis",
    feature = "adapter-kafka",
    feature = "adapter-es",
    feature = "adapter-minio"
))]
pub mod adapter;
/// 分布式协调层（分布式锁 / 租约 / 任务分发 / Redlock）。
#[cfg(feature = "coordination")]
pub mod coordination;
/// 可观测导出层（Prometheus / 链路追踪）。
#[cfg(feature = "observability")]
pub mod observability;
/// 安全防护层（租户隔离 / 访问控制 / 防注入 / nonce）。
#[cfg(feature = "security")]
pub mod security;
/// 流量接入层（HTTP/HTTPS / WebSocket）。
#[cfg(feature = "transport")]
pub mod transport;

// ---- 第三版新增 ----
/// gRPC 接入层（tonic + prost）。
#[cfg(feature = "grpc")]
pub mod grpc;
/// OTel 层（trace 传播 / OTLP 导出）。
#[cfg(feature = "otel")]
pub mod otel;
/// 生产级部署层（TLS / 优雅关闭 / K8s 探针 / 配置中心）。
#[cfg(feature = "production")]
pub mod production;

/// crate 版本标识，便于嵌入方在启动时记录。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
