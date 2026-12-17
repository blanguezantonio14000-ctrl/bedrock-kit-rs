//! Elasticsearch 检索适配（可选 `adapter-es` feature，基于 reqwest HTTP）。
//!
//! 用 ES REST API 完成索引与检索，避免引入重量级官方 SDK。

use async_trait::async_trait;
use serde_json::{json, Value};

/// ES 客户端（轻量 REST）。
#[derive(Debug, Clone)]
pub struct EsClient {
    base_url: String,
    http: reqwest::Client,
}

impl EsClient {
    /// 构造客户端。
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: reqwest::Client::new(),
        }
    }

    /// 索引一个文档。
    pub async fn index(&self, index: &str, id: &str, doc: &Value) -> Result<bool, String> {
        let url = format!("{}/{}/_doc/{}", self.base_url, index, id);
        let resp = self
            .http
            .put(&url)
            .json(doc)
            .send()
            .await
            .map_err(|e| format!("ES 索引请求失败: {}", e))?;
        Ok(resp.status().is_success())
    }

    /// 简单 match 检索，返回命中文档数组。
    pub async fn search(&self, index: &str, field: &str, text: &str) -> Result<Vec<Value>, String> {
        let url = format!("{}/{}/_search", self.base_url, index);
        let body = json!({
            "query": { "match": { field: text } }
        });
        let resp = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("ES 检索请求失败: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!("ES 检索返回 {}", resp.status()));
        }
        let json: Value = resp.json().await.map_err(|e| e.to_string())?;
        let hits = json["hits"]["hits"].as_array().cloned().unwrap_or_default();
        Ok(hits.into_iter().map(|h| h["_source"].clone()).collect())
    }
}

/// 检索器契约（便于替换实现/测试）。
#[async_trait]
pub trait SearchIndex: Send + Sync {
    /// 索引文档。
    async fn put(&self, index: &str, id: &str, doc: &Value) -> Result<bool, String>;
    /// 检索。
    async fn search(&self, index: &str, field: &str, text: &str) -> Result<Vec<Value>, String>;
}

#[async_trait]
impl SearchIndex for EsClient {
    async fn put(&self, index: &str, id: &str, doc: &Value) -> Result<bool, String> {
        self.index(index, id, doc).await
    }
    async fn search(&self, index: &str, field: &str, text: &str) -> Result<Vec<Value>, String> {
        self.search(index, field, text).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_url_normalize() {
        let c = EsClient::new("http://localhost:9200/");
        assert_eq!("http://localhost:9200", c.base_url);
    }
}
