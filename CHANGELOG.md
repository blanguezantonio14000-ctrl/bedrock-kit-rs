# 变更记录（三版演进）

本项目按三个版本迭代，每版对应架构图的一层能力扩展。版本编号以 git tag 标记：
`v1.0.0` / `v2.0.0` / `v3.0.0`。

> 说明：本仓库首次公开提交已包含 v1 + v2 的全部源码（两版开发在本地连续完成、合并推送），
> 因此 `v1.0.0` 与 `v2.0.0` 两个 tag 指向首次提交 `31f94c6`（annotated tag 中已注明），
> `v3.0.0` 指向本次企业商用版提交。三版的完整能力边界以本文件为准。

---

## [v3.0.0] — 企业商用版（本次）

主题：补齐架构图剩余全部能力 + 工程化。

### 新增
- **gRPC 接入**（`grpc` feature）：tonic + prost，proto 定义在 `proto/bedrock.proto`，
  `protoc-bin-vendored` 提供编译器（无需系统 protoc）；`BedrockGateway` 服务暴露
  脱敏/签名/相似度/健康检查四个 RPC。
- **生产级部署**（`production` feature）：TLS 证书注入（rustls，含开发自签证书生成）、
  优雅关闭（`ShutdownSignal` 排空计数）、K8s 探针（liveness/readiness/startup）、
  分层配置中心（defaults < 文件 < 环境变量）。
- **适配层剩余组件**：
  - Kafka 事件分发（`adapter-kafka`）：`EventPublisher` trait + 事件信封 + 内存实现；
  - Elasticsearch 检索（`adapter-es`）：REST 索引与 match 检索；
  - MinIO 对象存储（`adapter-minio`）：AWS Signature V4 预签名 + 删除对象。
- **Redlock 高可用**（`coordination` 增强）：多 Redis 节点多数派（quorum = N/2+1）锁，
  扣除获取耗时与时钟漂移后校验有效时间，Lua token 校验释放。
- **OTel 导出**（`otel` feature）：OTLP/HTTP JSON 导出器 + axum trace 传播中间件
  （traceparent 提取/注入）。
- **工程化**：GitHub Actions CI（多 feature 矩阵 + clippy -D warnings + cargo-deny 审计）、
  criterion 基准、SBOM（CycloneDX）生成、release-drafter 语义化发布、deny.toml 许可证白名单。
- **架构图**：`docs/ARCHITECTURE.md`（Mermaid 分层图 + 三版演进表）。

### 验证
- `cargo test --features full`：81 项全绿（65 单测 + 16 集成）。
- 14 个 feature 独立编译通过；clippy -D warnings 通过。

### 版本命名对齐
- Cargo 包版本由 `0.3.0` 对齐为 `3.0.0`，与 `v3.0.0` tag 及三版演进编号（v1/v2/v3）一致。
- README 依赖示例同步为 `version = "3"`。
- 提交前执行 `cargo fmt --all`，修复 CI 的 `cargo fmt --check` 失败项。

---

## [v2.0.0] — 运行时扩展版

主题：在 v1 内核之上补齐安全、接入、适配、协调、导出。

### 新增
- 安全层（`security`，零依赖）：租户隔离、RBAC+ABAC 访问控制、SQL/XSS/路径穿越检测、
  nonce 时间窗防重放。
- HTTP/HTTPS + WebSocket 接入（`transport`，axum）：中间件链
  限流→租户→签名→防重放→访问控制→防注入；路由 `/health` `/whoami` `/echo` `/ws`。
- Postgres 任务队列（`adapter-postgres`，sqlx）：幂等入队/租约 CAS/退避/死信。
- Redis 限流与缓存（`adapter-redis`）。
- 单实例分布式锁与租约（`coordination`）。
- Prometheus 文本导出与 W3C 链路追踪上下文（`observability`）。

### 设计
重依赖全部 optional，核心 default 构建仍零依赖（cargo tree 仅自身一个节点）。

---

## [v1.0.0] — 内核保真版

主题：从 Java 17 + TypeScript 零依赖组件集保真移植，并补运行时地基。

### 新增
- 5 组件保真移植（零依赖）：脱敏、服务签名（手写 SHA-256/HMAC，命中 Java 固定向量）、
  文本相似度（双通道 Jaccard）、防作弊规则、DB 任务队列策略。
- 运行时地基（`runtime`，零依赖）：令牌桶限流/租户限流/并发配额/超时/熔断、
  Worker 池/取消信号/有界优先队列、内存预算/水位/资源池/分片、指标/审计/告警。

### 设计
- 单一 Rust crate 统一 Java + TS 两套实现，消除双语言维护成本与行为漂移。
- 核心零外部依赖：SHA-256/HMAC、FNV、限流、退避全部手写或用 std。
- feature flags 按需裁剪，release 用 `opt-level="z"` + LTO + strip。
