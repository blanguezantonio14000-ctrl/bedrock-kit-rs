//! Trace 传播中间件（axum）：从 traceparent 头提取/生成 TraceContext 并注入请求扩展。

use crate::observability::trace::TraceContext;
use axum::extract::Request;
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;

/// 从 HeaderMap 提取 traceparent，无效则新建上下文。
pub fn extract_context(headers: &HeaderMap) -> TraceContext {
    headers
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .and_then(TraceContext::from_traceparent)
        .unwrap_or_else(TraceContext::new)
}

/// axum 中间件：把 TraceContext 注入 request extensions，并把 traceparent 写入响应头。
pub async fn trace_middleware(mut req: Request, next: Next) -> Response {
    let ctx = extract_context(req.headers());
    let traceparent = ctx.to_traceparent();
    req.extensions_mut().insert(ctx);
    let mut resp = next.run(req).await;
    // 响应回传 traceparent，便于调用方串联链路
    if let Ok(value) = traceparent.parse() {
        resp.headers_mut().insert("traceparent", value);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn extract_from_header() {
        let mut h = HeaderMap::new();
        let ctx = TraceContext::new();
        h.insert(
            "traceparent",
            HeaderValue::from_str(&ctx.to_traceparent()).unwrap(),
        );
        let got = extract_context(&h);
        assert_eq!(ctx.trace_id, got.trace_id);
    }

    #[test]
    fn extract_invalid_generates_new() {
        let mut h = HeaderMap::new();
        h.insert("traceparent", HeaderValue::from_static("garbage"));
        let got = extract_context(&h);
        assert_eq!(32, got.trace_id.to_hex().len());
    }
}
