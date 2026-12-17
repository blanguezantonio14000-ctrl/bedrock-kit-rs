# 基石 · BedrockKit-rs（第三版 · 企业商用）

> Rust 高性能运行时：流量安全 · 并发调度 · 内存管理 · 轻量可嵌入。
> 核心零依赖，传输/适配/协调/gRPC/部署层按需裁剪。

`bedrock-kit`（Java 17 + TypeScript 纯函数组件集）的 Rust 重构，按架构图三版演进。
重依赖全部为可选 feature，核心层始终零依赖。

**三版编号**（git tag + [CHANGELOG.md](CHANGELOG.md)）：

| 版本 | 主题 | 内容 |
| --- | --- | --- |
| `v1.0.0` | 内核保真 | 5 组件保真移植 + 运行时地基（限流/并发/内存/指标），零依赖 |
| `v2.0.0` | 运行时扩展 | 安全层 + HTTP/WS + Postgres/Redis 适配 + 分布式锁 + Prometheus/链路追踪 |
| `v3.0.0` | 企业商用 | gRPC + 生产部署 + Kafka/ES/MinIO + Redlock + OTel + 工程化 |

---

## 一、架构（对齐架构图）

![BedrockKit Rust 高性能运行时架构](docs/images/architecture.png)

> 图为 1536×1024 架构图，各模块标有实现版本（v1/v2/v3）；源文件 `docs/images/architecture.html`，可用 Edge/Chromium headless 重新导出。

功能迭代图（v1 → v2 → v3 能力演进，独立成图）：

![BedrockKit-rs 功能迭代图](docs/images/evolution.png)

> 三版源码：`docs/images/evolution.html` 与 `docs/images/architecture.html`，均可用 Edge/Chromium headless 重新导出。

分层职责：

| 层 | 内容 |
| --- | --- |
| 应用层 | 招聘 / 考试 / 企业服务等业务系统（可选接入） |
| 流量接入 | HTTP/HTTPS（axum） · gRPC（tonic） · WebSocket · 多租户 |
| Runtime 核心 | 安全防护 · 流量控制 · 调度执行 · 内存管理 · 可观测 · 分布式协调 |
| 可选组件 | Java / TypeScript 业务组件，按需集成，核心零依赖 |
| 适配层 | PostgreSQL · Redis · Kafka · Elasticsearch · Prometheus · MinIO |
| 设计目标 | 高性能低开销 · 内存安全可控 · 模块化可扩展 · 跨语言生态兼容 · 开箱即用 |

文字版 Mermaid 分层图与三版演进见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

---

## 二、第三版新增能力

| 能力 | 模块 / feature | 说明 |
| --- | --- | --- |
| gRPC 接入 | `grpc` | tonic + prost，protoc 由 vendored 提供；`BedrockGateway` 暴露脱敏/签名/相似度/健康检查 RPC |
| 生产部署 | `production` | TLS（rustls + 开发自签证书）、优雅关闭排空、K8s 探针、分层配置中心 |
| Kafka 适配 | `adapter-kafka` | `EventPublisher` trait + 事件信封 + 内存实现 |
| Elasticsearch | `adapter-es` | REST 索引与 match 检索 |
| MinIO | `adapter-minio` | AWS Signature V4 预签名 PUT + 对象删除 |
| Redlock | `coordination` | 多节点多数派锁（quorum=N/2+1），时钟漂移补偿，Lua 安全释放 |
| OTel | `otel` | OTLP/HTTP JSON 导出 + axum trace 传播中间件 |
| 工程化 | — | CI 多 feature 矩阵、clippy -D warnings、cargo-deny 审计、criterion 基准、SBOM、语义化发布 |

---

## 三、如何"变轻"

1. **核心零依赖**：`default` 组合下运行时依赖为 0（SHA-256/HMAC、FNV、令牌桶、退避全手写）。
   `cargo tree` 中出现的 tokio 仅为 dev-dependency（测试用），不进入发布产物。
2. **重依赖可选**：tonic/sqlx/redis/axum/reqwest 等全部 `optional`，由 feature 精确激活。
3. **独立编译**：15 个 feature 各自可单独 `cargo check --no-default-features --features <名>`。
4. **体积优先 release**：`opt-level="z"` + LTO + strip + panic=abort。

---

## 四、快速开始

```toml
# v1 核心（零依赖）
bedrock-kit-rs = "3"

# v3 全量
bedrock-kit-rs = { version = "3", features = ["v3"] }

# 按需组合
bedrock-kit-rs = { version = "3", features = ["grpc", "production", "otel"] }
```

```rust
// 核心组件（零依赖）
let out = bedrock_kit_rs::mask::redact("联系 13800138000");
let sig = bedrock_kit_rs::sign::sign("secret", "GET", "/api", "1700000000", "abc123");

// gRPC 服务（features=["grpc"]）
use bedrock_kit_rs::grpc::BedrockGrpcService;

// 生产部署（features=["production"]）
use bedrock_kit_rs::production::{ConfigCenter, ProbeState, ShutdownSignal};

// OTel 导出（features=["otel"]）
use bedrock_kit_rs::otel::OtlpExporter;
```

---

## 五、测试

```bash
cargo test --features full       # 全量：81 项
cargo clippy --features full -- -D warnings
cargo deny check                 # 需 cargo-deny
```

15 个 feature 独立编译、全量测试、clippy 严格检查全部通过。

---

## 六、与配套项目的关系

与 `saas-tenant-audit-rs`（垣衡多租户审计双服务）及原 `bedrock-kit`（Java/TS）配套，
但三者彼此独立。业务系统（招聘/考试/企业服务）按需选用。

## 许可证

MIT，见 `LICENSE`。
