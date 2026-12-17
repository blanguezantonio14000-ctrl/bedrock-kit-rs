//! 传输层集成测试：用 tower oneshot 直接驱动路由，无需真实监听端口。

#![cfg(feature = "transport")]

use bedrock_kit_rs::transport::http::{build_router, AppState, ServeConfig};
use std::sync::Arc;
use tower::ServiceExt;

fn sign_headers(
    secret: &str,
    method: &str,
    path: &str,
    ts: &str,
    nonce: &str,
    tenant: &str,
) -> Vec<(&'static str, String)> {
    let sig = bedrock_kit_rs::sign::sign(secret, method, path, ts, nonce);
    vec![
        ("X-Tenant-Id", tenant.to_string()),
        ("X-Subject", "user-1".to_string()),
        ("X-Roles", "reader".to_string()),
        ("X-Sig-Ts", ts.to_string()),
        ("X-Sig-Nonce", nonce.to_string()),
        ("X-Sig", sig),
    ]
}

#[tokio::test]
async fn health_no_auth() {
    let cfg = ServeConfig::new("127.0.0.1:0", "secret");
    let state = Arc::new(AppState::from_config(&cfg));
    let app = build_router(state);
    let req = axum::http::Request::builder()
        .uri("/health")
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(200, resp.status().as_u16());
}

#[tokio::test]
async fn whoami_requires_signature() {
    let cfg = ServeConfig::new("127.0.0.1:0", "secret");
    let state = Arc::new(AppState::from_config(&cfg));
    let app = build_router(state);
    let req = axum::http::Request::builder()
        .uri("/whoami")
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(401, resp.status().as_u16()); // 无签名头 → 401
}

#[tokio::test]
async fn whoami_with_valid_signature() {
    let cfg = ServeConfig::new("127.0.0.1:0", "secret");
    let state = Arc::new(AppState::from_config(&cfg));
    let app = build_router(state);
    let ts = bedrock_kit_rs::sign::now_ts();
    let nonce = bedrock_kit_rs::sign::new_nonce();
    let headers = sign_headers("secret", "GET", "/whoami", &ts, &nonce, "t1");

    let mut builder = axum::http::Request::builder().uri("/whoami");
    for (k, v) in headers {
        builder = builder.header(k, v);
    }
    let req = builder.body(axum::body::Body::empty()).unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(200, resp.status().as_u16(), "有效签名应放行");
}

#[tokio::test]
async fn replay_is_blocked() {
    let cfg = ServeConfig::new("127.0.0.1:0", "secret");
    let state = Arc::new(AppState::from_config(&cfg));
    let app = build_router(state.clone());
    let ts = bedrock_kit_rs::sign::now_ts();
    let nonce = bedrock_kit_rs::sign::new_nonce();
    let headers = sign_headers("secret", "GET", "/whoami", &ts, &nonce, "t1");

    let make_req = || {
        let mut b = axum::http::Request::builder().uri("/whoami");
        for (k, v) in &headers {
            b = b.header(*k, v.clone());
        }
        b.body(axum::body::Body::empty()).unwrap()
    };

    let r1 = app.clone().oneshot(make_req()).await.unwrap();
    assert_eq!(200, r1.status().as_u16());
    let r2 = app.oneshot(make_req()).await.unwrap();
    assert_eq!(401, r2.status().as_u16()); // 同 nonce 重放 → 401
    let snap = bedrock_kit_rs::transport::http::metrics_snapshot(&state);
    assert_eq!(Some(&1), snap.get("replay_blocked"));
}
