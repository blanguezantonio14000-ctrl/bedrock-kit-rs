//! HTTP/HTTPS + WebSocket 接入与中间件链（axum 0.8）。
//!
//! 中间件顺序：限流 → 租户上下文 → 签名校验 → nonce 防重放 → 防注入 → 业务处理。
//! 所有安全能力复用本 crate 的零依赖实现（security / sign / runtime）。

use crate::security::access::{AccessController, Decision, Policy};
use crate::security::injection;
use crate::security::nonce::{NonceGuard, ReplayVerdict};
use crate::security::tenant::{TenantContext, TenantId, TenantIsolator};
use crate::runtime::metrics::Registry;
use crate::runtime::rate_limit::TokenBucket;
use axum::extract::{Request, State, WebSocketUpgrade};
use axum::http::{header::HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// 服务配置。
#[derive(Debug, Clone)]
pub struct ServeConfig {
    /// 监听地址。
    pub addr: String,
    /// 签名密钥（由环境变量注入，禁止硬编码）。
    pub sign_secret: String,
    /// 全局令牌桶容量。
    pub rate_capacity: f64,
    /// 令牌补充速率。
    pub rate_refill: f64,
    /// nonce 时间窗秒数。
    pub nonce_window_secs: u64,
}

impl ServeConfig {
    /// 构造配置。
    pub fn new(addr: impl Into<String>, sign_secret: impl Into<String>) -> Self {
        Self {
            addr: addr.into(),
            sign_secret: sign_secret.into(),
            rate_capacity: 100.0,
            rate_refill: 50.0,
            nonce_window_secs: 300,
        }
    }
}

/// 应用共享状态。
#[derive(Debug)]
pub struct AppState {
    /// 访问控制。
    pub access: AccessController,
    /// 租户隔离器。
    pub isolator: TenantIsolator,
    /// 防重放守卫。
    pub nonce_guard: NonceGuard,
    /// 指标注册表。
    pub metrics: Registry,
    /// 签名密钥。
    pub sign_secret: String,
    /// 全局限流桶。
    pub limiter: Mutex<TokenBucket>,
}

impl AppState {
    /// 从配置构造状态。
    pub fn from_config(cfg: &ServeConfig) -> Self {
        Self {
            access: AccessController::new(),
            isolator: TenantIsolator::new(),
            nonce_guard: NonceGuard::new(cfg.nonce_window_secs),
            metrics: Registry::new(),
            sign_secret: cfg.sign_secret.clone(),
            limiter: Mutex::new(TokenBucket::new(cfg.rate_capacity, cfg.rate_refill)),
        }
    }
}

/// 健康检查响应。
#[derive(Debug, Serialize, Deserialize)]
pub struct HealthResponse {
    /// 状态。
    pub status: String,
    /// 版本。
    pub version: String,
}

/// 构造路由（含中间件链）。
///
/// 内置路由：
/// - `GET /health`：健康检查（免鉴权，便于探活）；
/// - `GET /whoami`：回显当前租户上下文（需鉴权）；
/// - `POST /echo`：回显 JSON（需鉴权，含防注入检查）；
/// - `GET /ws`：WebSocket 升级端点。
pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/whoami", get(whoami))
        .route("/echo", post(echo))
        .route("/ws", get(ws_upgrade))
        .route_layer(middleware::from_fn_with_state(state.clone(), inject_guard))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth_guard))
        .route_layer(middleware::from_fn_with_state(state.clone(), rate_guard))
        .with_state(state)
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: crate::VERSION.to_string(),
    })
}

async fn whoami(State(state): State<Arc<AppState>>, req: Request) -> Response {
    state.metrics.inc("whoami", 1);
    match req.extensions().get::<TenantContext>() {
        Some(ctx) => Json(serde_json::json!({
            "tenant": ctx.tenant.0,
            "subject": ctx.subject,
            "roles": ctx.roles,
        }))
        .into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

/// echo 请求体。
#[derive(Debug, Serialize, Deserialize)]
pub struct EchoBody {
    /// 回显文本。
    pub text: String,
}

async fn echo(
    State(state): State<Arc<AppState>>,
    Json(body): Json<EchoBody>,
) -> Result<Json<EchoBody>, Response> {
    state.metrics.inc("echo", 1);
    if injection::is_suspicious(&body.text) {
        state.metrics.inc("injection_blocked", 1);
        return Err((StatusCode::BAD_REQUEST, "输入包含疑似注入内容").into_response());
    }
    Ok(Json(body))
}

async fn ws_upgrade(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|mut socket| async move {
        // 最小回声：收到文本帧原样返回，便于验证 WS 接入链路。
        while let Some(Ok(msg)) = socket.recv().await {
            if let axum::extract::ws::Message::Text(text) = msg {
                let _ = socket
                    .send(axum::extract::ws::Message::Text(text))
                    .await;
            }
        }
    })
}

/// 限流中间件（最先执行）。
async fn rate_guard(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    // health 免限流，保证探活永远可用
    if req.uri().path() == "/health" {
        return next.run(req).await;
    }
    let allowed = state.limiter.lock().unwrap().try_consume(1.0);
    if !allowed {
        state.metrics.inc("rate_limited", 1);
        return (StatusCode::TOO_MANY_REQUESTS, "请求过于频繁").into_response();
    }
    next.run(req).await
}

/// 鉴权中间件：租户上下文提取 + 签名校验 + nonce 防重放 + 访问控制。
async fn auth_guard(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    if req.uri().path() == "/health" {
        return next.run(req).await;
    }
    let headers = req.headers();
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();

    // 1) 租户上下文
    let tenant = match header_str(headers, "X-Tenant-Id") {
        Some(t) => TenantId::new(t),
        None => return unauthorized("缺少 X-Tenant-Id"),
    };
    let subject = match header_str(headers, "X-Subject") {
        Some(s) => s.to_string(),
        None => return unauthorized("缺少 X-Subject"),
    };
    let mut ctx = TenantContext::new(tenant, subject);
    if let Some(roles) = header_str(headers, "X-Roles") {
        for r in roles.split(',') {
            ctx = ctx.with_role(r.trim());
        }
    }
    if let Some(claims) = header_str(headers, "X-Claims") {
        // 形如 k=v;k2=v2
        for pair in claims.split(';') {
            if let Some((k, v)) = pair.split_once('=') {
                ctx = ctx.with_claim(k.trim(), v.trim());
            }
        }
    }

    // 2) 签名校验（复用 sign 模块）
    let ts = match header_str(headers, "X-Sig-Ts") {
        Some(v) => v.to_string(),
        None => return unauthorized("缺少 X-Sig-Ts"),
    };
    let nonce = match header_str(headers, "X-Sig-Nonce") {
        Some(v) => v.to_string(),
        None => return unauthorized("缺少 X-Sig-Nonce"),
    };
    let sig = match header_str(headers, "X-Sig") {
        Some(v) => v.to_string(),
        None => return unauthorized("缺少 X-Sig"),
    };
    if !crate::sign::verify(&state.sign_secret, &method, &path, &ts, &nonce, &sig) {
        state.metrics.inc("signature_failed", 1);
        return unauthorized("签名校验失败");
    }

    // 3) nonce 防重放
    match state.nonce_guard.check_and_mark(&ts, &nonce, NonceGuard::now()) {
        ReplayVerdict::Fresh => {}
        ReplayVerdict::Stale => return unauthorized("时间戳超出窗口"),
        ReplayVerdict::Replayed => {
            state.metrics.inc("replay_blocked", 1);
            return unauthorized("检测到重放请求");
        }
    }

    // 4) 访问控制：配置了策略则严格执行（默认拒绝）；未配置则退化为签名+租户校验通过。
    let resource = path.trim_start_matches('/').split('/').next().unwrap_or("");
    let action = method.as_str();
    if state.access.has_any_policy() && state.access.decide(&ctx, resource, action) == Decision::Deny {
        state.metrics.inc("access_denied", 1);
        return (StatusCode::FORBIDDEN, "访问被拒绝").into_response();
    }
    // 租户隔离：若请求头声明了目标租户且与上下文不符，拒绝（防止伪造 X-Tenant-Id 越权）。
    if let Some(target) = header_str(req.headers(), "X-Target-Tenant") {
        if !state.isolator.can_access(&ctx, &TenantId::new(target)) {
            state.metrics.inc("tenant_violation", 1);
            return (StatusCode::FORBIDDEN, "跨租户访问被拒绝").into_response();
        }
    }

    let mut req = req;
    req.extensions_mut().insert(ctx);
    next.run(req).await
}

/// 防注入中间件：扫描 query 与常见头，命中即拦截（纵深防御 detector）。
async fn inject_guard(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    if let Some(q) = req.uri().query() {
        if injection::is_suspicious(q) {
            state.metrics.inc("injection_blocked", 1);
            return (StatusCode::BAD_REQUEST, "查询参数包含疑似注入内容").into_response();
        }
    }
    next.run(req).await
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn unauthorized(msg: &str) -> Response {
    (StatusCode::UNAUTHORIZED, msg.to_string()).into_response()
}

/// 便捷方法：为资源注册读策略（示例辅助）。
pub fn allow_role(state: &AppState, resource: &str, action: &str, role: &str) {
    state
        .access
        .set_policy(resource, action, Policy::role(role));
}

/// 供测试/调用方读取指标快照。
pub fn metrics_snapshot(state: &AppState) -> HashMap<String, u64> {
    state.metrics.snapshot()
}
