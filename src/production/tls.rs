//! TLS 证书注入（rustls）：从 PEM 加载证书与私钥，供 axum/tonic 启用 HTTPS。

use std::path::Path;

/// TLS 配置：证书链 PEM + 私钥 PEM 路径。
#[derive(Debug, Clone)]
pub struct TlsConfig {
    /// 证书链 PEM 路径。
    pub cert_path: String,
    /// 私钥 PEM 路径。
    pub key_path: String,
}

impl TlsConfig {
    /// 从路径构造。
    pub fn new(cert_path: impl Into<String>, key_path: impl Into<String>) -> Self {
        Self {
            cert_path: cert_path.into(),
            key_path: key_path.into(),
        }
    }

    /// 校验两个 PEM 文件存在且非空（不解析内容，解析在 build_server_config）。
    pub fn validate(&self) -> Result<(), String> {
        for p in [&self.cert_path, &self.key_path] {
            let path = Path::new(p);
            if !path.exists() {
                return Err(format!("TLS 文件不存在: {}", p));
            }
            let meta =
                std::fs::metadata(path).map_err(|e| format!("读取 TLS 文件失败 {}: {}", p, e))?;
            if meta.len() == 0 {
                return Err(format!("TLS 文件为空: {}", p));
            }
        }
        Ok(())
    }

    /// 构建 rustls ServerConfig（从 PEM 加载）。
    /// ring provider 无后量子算法支持，此处为兼容性显式采用。
    #[allow(deprecated)]
    pub fn build_server_config(&self) -> Result<rustls::ServerConfig, String> {
        self.validate()?;
        let cert_pem = std::fs::read(&self.cert_path).map_err(|e| e.to_string())?;
        let key_pem = std::fs::read(&self.key_path).map_err(|e| e.to_string())?;

        let certs = rustls_pemfile::certs(&mut cert_pem.as_slice())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("解析证书失败: {}", e))?;
        let key = rustls_pemfile::private_key(&mut key_pem.as_slice())
            .map_err(|e| format!("解析私钥失败: {}", e))?
            .ok_or_else(|| "未找到私钥".to_string())?;

        rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("构建 TLS provider 失败: {}", e))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("构建 TLS 配置失败: {}", e))
    }

    /// 生成开发用自签名证书（写入指定路径），仅用于本地/测试，生产必须用真实 CA 证书。
    pub fn generate_dev_cert(cert_path: &str, key_path: &str, domain: &str) -> Result<(), String> {
        let cert = rcgen::generate_simple_self_signed(vec![domain.to_string()])
            .map_err(|e| format!("生成自签名证书失败: {}", e))?;
        std::fs::write(cert_path, cert.cert.pem()).map_err(|e| e.to_string())?;
        std::fs::write(key_path, cert.key_pair.serialize_pem()).map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_missing_file() {
        let cfg = TlsConfig::new("/nonexistent/cert.pem", "/nonexistent/key.pem");
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn dev_cert_and_build_config() {
        let dir = std::env::temp_dir().join(format!("bk-tls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cert = dir.join("cert.pem");
        let key = dir.join("key.pem");
        let cert_s = cert.to_string_lossy().to_string();
        let key_s = key.to_string_lossy().to_string();
        TlsConfig::generate_dev_cert(&cert_s, &key_s, "localhost").unwrap();
        let cfg = TlsConfig::new(&cert_s, &key_s);
        assert!(cfg.validate().is_ok());
        assert!(cfg.build_server_config().is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }
}
