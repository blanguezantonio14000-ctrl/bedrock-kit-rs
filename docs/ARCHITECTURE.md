# BedrockKit-rs 架构（三版演进）

## 一、总体分层（对齐架构图）

```mermaid
flowchart TB
    subgraph APP["应用层（业务系统）"]
        A1[招聘系统]:::opt
        A2[考试系统]:::opt
        A3[企业服务]:::opt
        A4[其他业务]:::opt
    end

    subgraph INGRESS["流量接入层 · v2/v3"]
        B1[HTTP/HTTPS<br/>axum]:::v2
        B2[WebSocket<br/>axum-ws]:::v2
        B3[gRPC<br/>tonic+prost]:::v3
        B4[多租户接入<br/>tenant ctx]:::v2
    end

    subgraph CORE["BedrockKit Runtime（Rust 核心）"]
        direction LR
        C1["安全防护<br/>签名/租户/RBAC<br/>防注入/防重放"]:::v2
        C2["流量控制<br/>限流/配额<br/>超时/熔断"]:::v1
        C3["调度执行<br/>Worker池/取消<br/>有界队列/优先级"]:::v1
        C4["内存管理<br/>预算/水位<br/>资源隔离/分片"]:::v1
        C5["可观测<br/>指标/审计/告警"]:::v1
        C6["分布式协调<br/>Redlock/租约<br/>任务分发"]:::v3
    end

    subgraph COMP["可选组件（保真移植 · v1）"]
        D1[脱敏]:::v1
        D2[服务签名]:::v1
        D3[文本相似度]:::v1
        D4[防作弊规则]:::v1
        D5[DB任务队列]:::v1
    end

    subgraph ADAPTER["适配层 Adapters（不作为强制依赖）"]
        E1[PostgreSQL<br/>sqlx]:::v2
        E2[Redis<br/>限流/缓存]:::v2
        E3[Kafka<br/>事件分发]:::v3
        E4[Elasticsearch<br/>检索]:::v3
        E5[MinIO<br/>对象存储]:::v3
        E6[Prometheus/OTel<br/>导出]:::v3
    end

    APP --> INGRESS --> CORE
    CORE --> COMP
    CORE --> ADAPTER

    classDef v1 fill:#dbeafe,stroke:#3b82f6,color:#1e3a8a
    classDef v2 fill:#ccfbf1,stroke:#14b8a6,color:#134e4a
    classDef v3 fill:#fef3c7,stroke:#f59e0b,color:#78350f
    classDef opt fill:#f3f4f6,stroke:#9ca3af,color:#374151
```

## 二、三版演进

| 版本 | 主题 | 落地内容 | 依赖策略 |
| --- | --- | --- | --- |
| **v1.0.0** | 内核保真 | 5 组件从 Java/TS 保真移植（脱敏/签名/相似度/防作弊/DB队列策略）+ 运行时地基（限流/并发/内存/指标） | 零运行时依赖 |
| **v2.0.0** | 运行时扩展 | 安全层（租户/RBAC/防注入/防重放）、HTTP+WS 接入、Postgres/Redis 适配、单实例分布式锁、Prometheus 导出、链路追踪 | 重依赖全 optional |
| **v3.0.0** | 企业商用 | gRPC、生产部署（TLS/优雅关闭/K8s探针/配置中心）、Kafka/ES/MinIO 适配、Redlock 高可用、OTel 导出、基准/CI/SBOM/审计/语义化发布 | 全部可选 feature |

## 三、裁剪（"变轻"的核心）

- `default`：仅 v1 的 5 组件，`cargo tree` 只有自身一个节点（零依赖）。
- `--features v2`：加运行时与安全层（仍零依赖）+ HTTP 接入与适配。
- `--features v3`（= full）：全部能力。
- 每个能力可单独开关，如 `--no-default-features --features mask` 只编脱敏。

## 四、依赖方向

```
业务系统 → 流量接入(gRPC/HTTP/WS) → Runtime 内核 → 可选组件
                                          ↓
                                       适配层(Postgres/Redis/Kafka/ES/MinIO/OTel)
```

- 内核不依赖任何适配层；适配层实现内核定义的 trait。
- 核心层零依赖；重依赖仅由对应 feature 激活，不下沉到内核。

## 五、关键设计决策（ADR 摘要）

1. **核心零依赖**：SHA-256/HMAC、FNV、令牌桶、退避、防注入全手写或用 std。
2. **适配层 trait 解耦**：同步 `TaskQueueStore` 留在核心，异步 `AsyncTaskQueueStore` 在适配层。
3. **protoc vendored**：gRPC 用 `protoc-bin-vendored` 提供编译器，无需系统安装 protoc。
4. **OTel 轻量导出**：直接构造 OTLP JSON 走 HTTP，不引入完整 OTel SDK。
5. **Redlock 多数派**：N 节点 quorum = N/2+1，扣除获取耗时与时钟漂移后校验有效时间。
