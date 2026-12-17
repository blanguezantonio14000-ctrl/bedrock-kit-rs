//! gRPC 接入层（可选 `grpc` feature，基于 tonic + prost）。
//!
//! 把核心组件（脱敏/签名/相似度）以标准 gRPC 服务暴露，供多语言业务系统调用。
//! proto 定义在 `proto/bedrock.proto`，protoc 由 vendored 提供，无需系统安装。

pub mod server;

/// 编译期生成的 proto 模块（生成代码由 prost 产出，豁免 missing_docs）。
#[allow(missing_docs)]
pub mod pb {
    tonic::include_proto!("bedrock.v1");
}

pub use server::BedrockGrpcService;
