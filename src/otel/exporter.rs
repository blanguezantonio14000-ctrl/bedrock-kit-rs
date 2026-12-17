//! OTLP/HTTP 导出器（轻量）：把指标以 OTLP JSON 格式 POST 到 Collector。
//!
//! 不引入 opentelemetry SDK，直接构造 OTLP JSON payload，通过 reqwest 发送，
//! 兼容任何支持 OTLP/HTTP 的 Collector（如 otelcol-contrib）。

use serde_json::{json, Value};

/// OTLP/HTTP 导出器。
#[derive(Debug, Clone)]
pub struct OtlpExporter {
    /// Collector 的 OTLP metrics 端点（如 http://localhost:4318/v1/metrics）。
    pub endpoint: String,
    http: reqwest::Client,
}

impl OtlpExporter {
    /// 构造。
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            http: reqwest::Client::new(),
        }
    }

    /// 把 name→value 的计数指标构造为 OTLP JSON payload。
    pub fn build_payload(metrics: &[(String, u64)]) -> Value {
        let metrics_json: Vec<Value> = metrics
            .iter()
            .map(|(name, value)| {
                json!({
                    "name": name,
                    "description": "",
                    "unit": "1",
                    "sum": {
                        "dataPoints": [{
                            "attributes": [],
                            "startTimeUnixNano": "0",
                            "timeUnixNano": "0",
                            "asInt": value.to_string()
                        }],
                        "aggregationTemporality": 2,
                        "isMonotonic": true
                    }
                })
            })
            .collect();
        json!({
            "resourceMetrics": [{
                "resource": { "attributes": [] },
                "scopeMetrics": [{
                    "scope": { "name": "bedrock-kit-rs" },
                    "metrics": metrics_json
                }]
            }]
        })
    }

    /// 导出指标到 Collector，成功返回 true。
    pub async fn export(&self, metrics: &[(String, u64)]) -> Result<bool, String> {
        let payload = Self::build_payload(metrics);
        let resp = self
            .http
            .post(&self.endpoint)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("OTLP 导出失败: {}", e))?;
        Ok(resp.status().is_success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_shape() {
        let payload = OtlpExporter::build_payload(&[("req_total".into(), 5)]);
        let rm = &payload["resourceMetrics"][0];
        assert_eq!("bedrock-kit-rs", rm["scopeMetrics"][0]["scope"]["name"]);
        assert_eq!("req_total", rm["scopeMetrics"][0]["metrics"][0]["name"]);
        assert_eq!(
            "5",
            rm["scopeMetrics"][0]["metrics"][0]["sum"]["dataPoints"][0]["asInt"]
        );
    }
}
