//! 第三版集成测试：gRPC / 生产部署 / 适配层 / Redlock / OTel。

#[cfg(feature = "grpc")]
#[test]
fn grpc_gateway_core_parity() {
    use bedrock_kit_rs::grpc::pb::bedrock_gateway_server::BedrockGateway;
    use bedrock_kit_rs::grpc::pb::{RedactRequest, SignRequest, SimilarityRequest};
    use bedrock_kit_rs::grpc::BedrockGrpcService;
    use tokio::runtime::Runtime;

    let rt = Runtime::new().unwrap();
    rt.block_on(async {
        let svc = BedrockGrpcService;
        let red = svc
            .redact(tonic::Request::new(RedactRequest {
                text: "手机 13800138000".into(),
            }))
            .await
            .unwrap()
            .into_inner();
        assert!(red.redacted.contains("138****8000"));
        assert!(red.contains_sensitive);

        let sig = svc
            .sign(tonic::Request::new(SignRequest {
                secret: "test-secret".into(),
                method: "get".into(),
                path: "/api/v1/test".into(),
                ts: "1700000000".into(),
                nonce: "abc123".into(),
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(
            sig.signature,
            "c4dce9d484c80eecbbe48dd0299e353903178fbac13d12e074281b8864473afa"
        );

        let sim = svc
            .similarity(tonic::Request::new(SimilarityRequest {
                a: "相同文本".into(),
                b: "相同文本".into(),
            }))
            .await
            .unwrap()
            .into_inner();
        assert!((sim.score - 1.0).abs() < 0.001);
    });
}

#[cfg(feature = "production")]
#[test]
fn production_lifecycle_and_config() {
    use bedrock_kit_rs::production::{ConfigCenter, ProbeState, ShutdownSignal};
    let cfg = ConfigCenter::new();
    cfg.load_defaults(&[("port", "8080")]);
    assert_eq!("8080", cfg.get_or("port", "0"));

    let life = ShutdownSignal::new();
    let probe = ProbeState::new(life.clone());
    probe.mark_ready();
    assert!(probe.is_ready());
    life.trigger();
    assert!(!probe.is_ready());
}

#[cfg(feature = "adapter-kafka")]
#[test]
fn kafka_event_publish() {
    use bedrock_kit_rs::adapter::kafka::{EventEnvelope, EventPublisher, InMemoryPublisher};
    use tokio::runtime::Runtime;
    let rt = Runtime::new().unwrap();
    rt.block_on(async {
        let p = InMemoryPublisher::new();
        p.publish(&EventEnvelope::new("orders", None, "payload"))
            .await
            .unwrap();
        assert_eq!(1, p.published().len());
    });
}

#[cfg(feature = "adapter-minio")]
#[test]
fn minio_presign() {
    use bedrock_kit_rs::adapter::minio::{MinioClient, MinioConfig};
    let c = MinioClient::new(MinioConfig {
        endpoint: "http://localhost:9000".into(),
        access_key: "AK".into(),
        secret_key: "SK".into(),
        region: "us-east-1".into(),
        bucket: "b".into(),
    });
    let url = c.presign_put("k", 60);
    assert!(url.contains("X-Amz-Signature="));
}

#[cfg(feature = "otel")]
#[test]
fn otel_export_payload() {
    use bedrock_kit_rs::otel::OtlpExporter;
    let p = OtlpExporter::build_payload(&[("req".into(), 3)]);
    assert_eq!(
        "req",
        p["resourceMetrics"][0]["scopeMetrics"][0]["metrics"][0]["name"]
    );
}
