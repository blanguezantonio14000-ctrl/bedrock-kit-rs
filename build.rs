//! 编译期生成 gRPC 代码：protoc 由 protoc-bin-vendored 提供，无需系统安装 protoc。
//! 仅 `grpc` feature 开启时执行。

fn main() {
    println!("cargo:rerun-if-changed=proto/bedrock.proto");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(feature = "grpc")]
    {
        // 指向 vendored protoc 二进制
        let protoc = protoc_bin_vendored::protoc_bin_path().expect("vendored protoc 路径解析失败");
        std::env::set_var("PROTOC", &protoc);

        tonic_build::configure()
            .build_server(true)
            .build_client(true)
            .compile_protos(&["proto/bedrock.proto"], &["proto/"])
            .expect("proto 编译失败");
    }

    #[cfg(not(feature = "grpc"))]
    {
        // 未开启 grpc 时无需 protoc，空操作
    }
}
