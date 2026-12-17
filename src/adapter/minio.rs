//! MinIO 对象存储适配（可选 `adapter-minio` feature）。
//!
//! 实现 AWS Signature V4 签名（用 hmac/sha2/hex），通过 reqwest 走 S3 兼容 API，
//! 不引入 aws-sdk 重量级依赖。

use chrono::Utc;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

/// MinIO / S3 客户端配置。
#[derive(Debug, Clone)]
pub struct MinioConfig {
    /// 服务地址（如 http://localhost:9000）。
    pub endpoint: String,
    /// 访问密钥。
    pub access_key: String,
    /// 秘密密钥。
    pub secret_key: String,
    /// 区域。
    pub region: String,
    /// 桶名。
    pub bucket: String,
}

/// MinIO 客户端。
#[derive(Debug, Clone)]
pub struct MinioClient {
    cfg: MinioConfig,
    http: reqwest::Client,
}

impl MinioClient {
    /// 构造客户端。
    pub fn new(cfg: MinioConfig) -> Self {
        Self {
            cfg,
            http: reqwest::Client::new(),
        }
    }

    /// 计算 AWS Signature V4 的签名密钥。
    fn signing_key(secret: &str, date: &str, region: &str, service: &str) -> Vec<u8> {
        fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
            let mut m = Hmac::<Sha256>::new_from_slice(key).unwrap();
            m.update(data);
            m.finalize().into_bytes().to_vec()
        }
        let k_date = hmac(secret.as_bytes(), date.as_bytes());
        let k_region = hmac(&k_date, region.as_bytes());
        let k_service = hmac(&k_region, service.as_bytes());
        hmac(&k_service, b"s3")
    }

    /// 生成对象上传预签名 PUT URL（供调用方直传，凭证不暴露给前端）。
    pub fn presign_put(&self, object_key: &str, expires_secs: u64) -> String {
        let amz_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let date = &amz_date[..8];
        let host = self
            .cfg
            .endpoint
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        let canonical_uri = format!("/{}/{}", self.cfg.bucket, object_key);
        let signed_headers = "host";
        let canonical_request = format!(
            "PUT\n{}\n\nhost:{}\n\n{}\nUNSIGNED-PAYLOAD",
            canonical_uri, host, signed_headers
        );
        let scope = format!("{}/{}/s3/aws4_request", date, self.cfg.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{}\n{}\n{}",
            amz_date,
            scope,
            hex::encode(Sha256::digest(canonical_request.as_bytes()))
        );
        let sig = {
            let key = Self::signing_key(&self.cfg.secret_key, date, &self.cfg.region, "s3");
            let mut m = Hmac::<Sha256>::new_from_slice(&key).unwrap();
            m.update(string_to_sign.as_bytes());
            hex::encode(m.finalize().into_bytes())
        };
        format!(
            "{}{}?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential={}%2F{}&X-Amz-Date={}&X-Amz-Expires={}&X-Amz-SignedHeaders={}&X-Amz-Signature={}",
            self.cfg.endpoint,
            canonical_uri,
            self.cfg.access_key,
            scope,
            amz_date,
            expires_secs,
            signed_headers,
            sig
        )
    }

    /// 删除对象。
    pub async fn delete_object(&self, object_key: &str) -> Result<bool, String> {
        let url = format!("{}/{}/{}", self.cfg.endpoint, self.cfg.bucket, object_key);
        let resp = self
            .http
            .delete(&url)
            .send()
            .await
            .map_err(|e| format!("删除对象失败: {}", e))?;
        Ok(resp.status().is_success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> MinioConfig {
        MinioConfig {
            endpoint: "http://localhost:9000".into(),
            access_key: "AK".into(),
            secret_key: "SK".into(),
            region: "us-east-1".into(),
            bucket: "test".into(),
        }
    }

    #[test]
    fn signing_key_deterministic() {
        let a = MinioClient::signing_key("secret", "20260101", "us-east-1", "s3");
        let b = MinioClient::signing_key("secret", "20260101", "us-east-1", "s3");
        assert_eq!(a, b);
        assert_ne!(
            a,
            MinioClient::signing_key("other", "20260101", "us-east-1", "s3")
        );
    }

    #[test]
    fn presign_contains_params() {
        let c = MinioClient::new(cfg());
        let url = c.presign_put("a/b.txt", 3600);
        assert!(url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(url.contains("X-Amz-Signature="));
        assert!(url.contains("/test/a/b.txt"));
    }
}
