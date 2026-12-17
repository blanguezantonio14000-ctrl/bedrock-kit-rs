# 基石 · BedrockKit-rs（第二版）

> Rust 高性能运行时：流量安全 · 并发调度 · 内存管理 · 轻量可嵌入。
> 核心零依赖，传输/适配/协调层按需裁剪。

这是 `bedrock-kit`（Java 17 + TypeScript 纯函数组件集）的 Rust 重构。
**第二版**在第一版（5 组件保真移植 + 运行时地基）之上，按架构图补齐了
安全防护层、流量接入层（HTTP/WS）、适配层（Postgres/Redis）、分布式协调、
可观测导出。重依赖全部作为可选 feature，核心层仍为零依赖。

---

## 一、架构对照（vs 架构图）

| 架构图层 | 实现模块 | 依赖 | 状态 |
| --- | --- | --- | --- |
| 可选组件（脱敏/签名/相似度/防作弊/DB队列） | `mask` `sign` `similarity` `proctor` `queue` | 零 | ✅ 保真移植 |
| 安全防护层：签名校验 | `sign`（手写 SHA-256/HMAC） | 零 | ✅ 固定向量一致 |
| 安全防护层：租户隔离/访问控制/防注入/防重放 | `security` | 零 | ✅ 第二版新增 |
| 流量控制层：限流/配额/超时/熔断 | `runtime::rate_limit` | 零 | ✅ |
| 调度执行层：Worker池/取消/有界队列/优先级 | `runtime::concurrency` | 零 | ✅ |
| 内存管理层：预算/水位/资源池/分片 | `runtime::memory` | 零 | ✅ |
| 可观测性（内核计数） | `runtime::metrics` | 零 | ✅ |
| 流量接入：HTTP/HTTPS、WebSocket | `transport`（axum） | 可选 | ✅ 第二版新增 |
| 流量接入：gRPC | — | — | ⏳ 环境缺 protoc，留待后续 |
| 适配层：PostgreSQL（任务/审计） | `adapter::postgres`（sqlx） | 可选 | ✅ 第二版新增 |
| 适配层：Redis（缓存/限流） | `adapter::redis_store` | 可选 | ✅ 第二版新增 |
| 适配层：Kafka / ES / MinIO | — | — | ⏳ 出口抽象已留，具体实现待续 |
| 分布式协调：分布式锁/租约 | `coordination::lock`（Redis Lua） | 可选 | ✅ 第二版新增 |
| 分布式协调：任务分发/状态同步 | `coordination::dispatch` | 可选 | ✅ 第二版新增 |
| 可观测导出：Prometheus 文本 / 链路追踪 | `observability` | 可选 | ✅ 第二版新增 |

---

## 二、如何"变轻"（核心设计）

1. **核心零依赖**：`default` / `runtime` / `security` 组合下 `cargo tree` 只有自身一个节点。
   SHA-256/HMAC、FNV、令牌桶、退避、防注入全手写或用 std。
2. **重依赖按需裁剪**：axum / sqlx / redis / tokio 全部 `optional`，由 feature 精确激活。

   | 构建组合 | release rlib 体积 |
   | --- | --- |
   | `--no-default-features`（空核） | 7.6 KB |
   | `default`（5 组件，零依赖） | ~48 KB |
   | `--features full`（第二版全量） | 2.2 MB |

   嵌入网关/边车时只带所需能力，攻击面与内存占用同步下降。
3. **适配层解耦**：`TaskQueueStore`（同步核心）/ `AsyncTaskQueueStore`（异步适配）只定义契约，
   不绑定具体驱动；可观测导出也只产出纯文本，不绑定 Prometheus/OpenTelemetry SDK。
4. **体积优先 release 配置**：`opt-level="z"` + LTO + `strip` + `panic="abort"`。

---

## 三、距企业商用还需补什么

已完成第一/二版后，剩余差距按优先级：

| 优先级 | 缺口 | 说明 |
| --- | --- | --- |
| P0 | gRPC 接入 | 需引入 prost/tonic 与 protoc 代码生成；当前环境缺 protoc |
| P0 | 生产级部署 | TLS 证书注入、优雅关闭、K8s 探针、配置中心 |
| P1 | Kafka / ES / MinIO 适配 | 架构图适配层剩余组件；出口抽象已预留 |
| P1 | 分布式锁高可用 | 当前为单实例 Redis 锁；生产需 Redlock 多节点方案 |
| P1 | 可观测 exporter | Prometheus 文本已可导出；接 OTel SDK 与 trace 传播中间件 |
| P2 | 基准与工程化 | criterion 基准、CI、SBOM、安全审计、语义化发布 |

---

## 四、快速开始

```toml
# 核心（零依赖）
bedrock-kit-rs = "0.2"

# 第二版全量
bedrock-kit-rs = { version = "0.2", features = ["v2"] }

# 只要传输层 + 安全
bedrock-kit-rs = { version = "0.2", features = ["transport", "security", "sign"] }
```

代码用法：

```rust
// 1) 核心组件（零依赖）
let out = bedrock_kit_rs::mask::redact("联系 13800138000 邮箱 zhangsan@example.com");
let sig = bedrock_kit_rs::sign::sign("secret", "GET", "/api/v1/items", "1700000000", "abc123");

// 2) 安全防护（零依赖）
use bedrock_kit_rs::security::nonce::NonceGuard;
let guard = NonceGuard::new(300);
// guard.check_and_mark(ts, nonce, now) -> Fresh / Stale / Replayed

// 3) HTTP 接入（features=["transport","sign","runtime","security"]）
use bedrock_kit_rs::transport::http::{build_router, AppState, ServeConfig};
let cfg = ServeConfig::new("127.0.0.1:8080", std::env::var("SIGN_SECRET").unwrap());
let state = std::sync::Arc::new(AppState::from_config(&cfg));
let app = build_router(state);
// axum::serve(listener, app).await  // 由调用方启动
```

HTTP 中间件链顺序：限流 → 租户上下文提取 → 签名校验 → nonce 防重放 → 访问控制 → 防注入。
内置路由：`GET /health`（免鉴权探活）、`GET /whoami`、`POST /echo`、`GET /ws`（WebSocket 回声）。

---

## 五、测试

```bash
cargo test                                       # 默认 5 组件
cargo test --features full                       # 全量：49 单测 + 11 集成
cargo test --no-default-features --features security   # 安全层（零依赖）
cargo tree                                       # 核心零依赖确认：只有自身一个节点
```

结果：`full` 全绿；8 个核心 feature 单独编译全通过。

---

## 六、与配套项目的关系

与 `saas-tenant-audit-rs`（垣衡多租户审计双服务）及原 `bedrock-kit`（Java/TS）配套，
但三者彼此独立。垣衡提供租户/审计服务，本库提供可嵌入的通用组件与运行时地基，
业务系统（招聘/考试/企业服务）按需选用。

## 许可证

MIT，见 `LICENSE`。
