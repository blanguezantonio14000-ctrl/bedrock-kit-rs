//! 跨模块集成测试：验证与 Java/TS 旧版行为保真，以及零依赖裁剪可用。

#[cfg(feature = "sign")]
#[test]
fn sign_vector_parity() {
    // Java ServiceSigner 固定向量
    assert_eq!(
        bedrock_kit_rs::sign::sign("test-secret", "get", "/api/v1/test", "1700000000", "abc123"),
        "c4dce9d484c80eecbbe48dd0299e353903178fbac13d12e074281b8864473afa"
    );
}

#[cfg(feature = "mask")]
#[test]
fn mask_parity() {
    let out = bedrock_kit_rs::mask::redact(
        "联系 13800138000 邮箱 zhangsan@example.com 身份证 110101199001011234",
    );
    assert!(out.contains("138****8000"));
    assert!(out.contains("z***@example.com"));
    assert!(out.contains("110101********1234"));
    assert!(!bedrock_kit_rs::mask::contains_sensitive(&out));
}

#[cfg(all(feature = "similarity"))]
#[test]
fn similarity_parity() {
    assert!(
        (bedrock_kit_rs::similarity::of("缓存穿透用布隆过滤器解决", "分布式锁用redis的setnx实现")
            - 0.0)
            .abs()
            < 0.3
    );
    assert!(
        (bedrock_kit_rs::similarity::of(
            "线程安全依靠锁和原子类保证并发正确",
            "线程安全依靠锁和原子类保证并发正确"
        ) - 1.0)
            .abs()
            < 0.001
    );
}

#[cfg(feature = "runtime")]
#[test]
fn runtime_smoke() {
    use bedrock_kit_rs::runtime::concurrency::BoundedPriorityQueue;
    use bedrock_kit_rs::runtime::rate_limit::TokenBucket;
    let mut bucket = TokenBucket::new(1.0, 0.0);
    assert!(bucket.try_consume(1.0));
    assert!(!bucket.try_consume(1.0));

    let mut q = BoundedPriorityQueue::new(2);
    q.push(1, "a").unwrap();
    q.push(5, "b").unwrap();
    assert_eq!("b", q.pop().unwrap().payload);
}
