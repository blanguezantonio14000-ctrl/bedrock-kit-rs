//! 第二版集成测试：安全层、协调层、可观测导出的跨模块行为。

#[cfg(feature = "security")]
#[test]
fn security_chain() {
    use bedrock_kit_rs::security::access::{AccessController, Policy};
    use bedrock_kit_rs::security::injection;
    use bedrock_kit_rs::security::nonce::{NonceGuard, ReplayVerdict};
    use bedrock_kit_rs::security::tenant::{TenantContext, TenantId, TenantIsolator};

    let ctx = TenantContext::new(TenantId::new("t1"), "u1").with_role("reader");
    let ac = AccessController::new();
    ac.set_policy("doc", "GET", Policy::role("reader"));
    assert!(ac.is_allowed(&ctx, "doc", "GET"));
    assert!(!ac.is_allowed(&ctx, "doc", "DELETE"));

    let iso = TenantIsolator::new();
    assert!(iso.can_access(&ctx, &TenantId::new("t1")));
    assert!(!iso.can_access(&ctx, &TenantId::new("t2")));

    assert!(injection::is_suspicious("x' UNION SELECT * FROM t--"));

    let guard = NonceGuard::new(300);
    let ts = NonceGuard::now().to_string();
    assert_eq!(
        ReplayVerdict::Fresh,
        guard.check_and_mark(&ts, "n1", NonceGuard::now())
    );
    assert_eq!(
        ReplayVerdict::Replayed,
        guard.check_and_mark(&ts, "n1", NonceGuard::now())
    );
}

#[cfg(feature = "coordination")]
#[test]
fn coordination_dispatch() {
    use bedrock_kit_rs::coordination::dispatch::{DispatchState, DispatchTable, InstanceId};
    let t = DispatchTable::new();
    t.register(7);
    assert!(t.claim(7, InstanceId::new("w1")));
    assert!(!t.claim(7, InstanceId::new("w2")));
    t.complete(7);
    assert_eq!(Some(DispatchState::Done), t.get(7).map(|s| s.state));
}

#[cfg(feature = "observability")]
#[test]
fn observability_exports() {
    use bedrock_kit_rs::observability::{CounterVec, TraceContext};
    let cv = CounterVec::new("req_total", "请求数");
    cv.inc(&[("code", "200")], 2);
    assert!(cv.render().contains("req_total{code=\"200\"} 2"));

    let ctx = TraceContext::new();
    let parsed = TraceContext::from_traceparent(&ctx.to_traceparent()).unwrap();
    assert_eq!(ctx.trace_id, parsed.trace_id);
}
