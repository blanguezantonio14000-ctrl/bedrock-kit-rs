//! BedrockGateway gRPC 服务实现（复用核心零依赖组件）。

use super::pb::bedrock_gateway_server::BedrockGateway;
use super::pb::{
    HealthRequest, HealthResponse, RedactRequest, RedactResponse, SignRequest, SignResponse,
    SimilarityRequest, SimilarityResponse,
};
use tonic::{Request, Response, Status};

/// gRPC 服务：无状态，直接委托核心层。
#[derive(Debug, Default)]
pub struct BedrockGrpcService;

#[tonic::async_trait]
impl BedrockGateway for BedrockGrpcService {
    async fn redact(
        &self,
        request: Request<RedactRequest>,
    ) -> Result<Response<RedactResponse>, Status> {
        let text = &request.into_inner().text;
        let redacted = crate::mask::redact(text);
        let contains = crate::mask::contains_sensitive(text);
        Ok(Response::new(RedactResponse {
            redacted,
            contains_sensitive: contains,
        }))
    }

    async fn sign(&self, request: Request<SignRequest>) -> Result<Response<SignResponse>, Status> {
        let r = request.into_inner();
        if r.secret.is_empty() {
            return Err(Status::invalid_argument("secret 不能为空"));
        }
        let sig = crate::sign::sign(&r.secret, &r.method, &r.path, &r.ts, &r.nonce);
        Ok(Response::new(SignResponse { signature: sig }))
    }

    async fn similarity(
        &self,
        request: Request<SimilarityRequest>,
    ) -> Result<Response<SimilarityResponse>, Status> {
        let r = request.into_inner();
        let score = crate::similarity::of(&r.a, &r.b);
        Ok(Response::new(SimilarityResponse { score }))
    }

    async fn health(
        &self,
        _request: Request<HealthRequest>,
    ) -> Result<Response<HealthResponse>, Status> {
        Ok(Response::new(HealthResponse {
            status: "ok".to_string(),
            version: crate::VERSION.to_string(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn grpc_service_methods() {
        let svc = BedrockGrpcService;
        let r = svc
            .redact(Request::new(RedactRequest {
                text: "手机 13800138000".to_string(),
            }))
            .await
            .unwrap()
            .into_inner();
        assert!(r.redacted.contains("138****8000"));
        assert!(r.contains_sensitive);

        let s = svc
            .sign(Request::new(SignRequest {
                secret: "test-secret".to_string(),
                method: "get".to_string(),
                path: "/api/v1/test".to_string(),
                ts: "1700000000".to_string(),
                nonce: "abc123".to_string(),
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(
            s.signature,
            "c4dce9d484c80eecbbe48dd0299e353903178fbac13d12e074281b8864473afa"
        );

        let sim = svc
            .similarity(Request::new(SimilarityRequest {
                a: "相同文本".to_string(),
                b: "相同文本".to_string(),
            }))
            .await
            .unwrap()
            .into_inner();
        assert!((sim.score - 1.0).abs() < 0.001);
    }
}
