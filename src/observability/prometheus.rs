//! Prometheus 文本格式导出（零额外依赖，纯 std 生成 exposition 文本）。

use crate::runtime::metrics::Registry;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// 带标签的计数器向量：label 组合 → 计数值。
#[derive(Debug, Clone, Default)]
pub struct CounterVec {
    name: String,
    help: String,
    values: Arc<RwLock<HashMap<String, u64>>>,
}

impl CounterVec {
    /// 构造。
    pub fn new(name: impl Into<String>, help: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            help: help.into(),
            values: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// 给指定标签组合增加计数（标签为 key=value 对，按给定顺序拼接）。
    pub fn inc(&self, labels: &[(&str, &str)], n: u64) {
        let key = render_labels(labels);
        let mut map = self.values.write().unwrap();
        *map.entry(key).or_insert(0) += n;
    }

    /// 导出该指标 Prometheus 文本。
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# HELP {} {}\n", self.name, self.help));
        out.push_str(&format!("# TYPE {} counter\n", self.name));
        let map = self.values.read().unwrap();
        let mut keys: Vec<_> = map.keys().collect();
        keys.sort();
        for k in keys {
            out.push_str(&format!("{}{} {}\n", self.name, k, map[k]));
        }
        out
    }
}

/// 带标签的仪表向量（可增可减）。
#[derive(Debug, Clone, Default)]
pub struct GaugeVec {
    name: String,
    help: String,
    values: Arc<RwLock<HashMap<String, f64>>>,
}

impl GaugeVec {
    /// 构造。
    pub fn new(name: impl Into<String>, help: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            help: help.into(),
            values: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// 设置指定标签组合的值。
    pub fn set(&self, labels: &[(&str, &str)], value: f64) {
        let key = render_labels(labels);
        self.values.write().unwrap().insert(key, value);
    }

    /// 导出文本。
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# HELP {} {}\n", self.name, self.help));
        out.push_str(&format!("# TYPE {} gauge\n", self.name));
        let map = self.values.read().unwrap();
        let mut keys: Vec<_> = map.keys().collect();
        keys.sort();
        for k in keys {
            out.push_str(&format!("{}{} {}\n", self.name, k, map[k]));
        }
        out
    }
}

fn render_labels(labels: &[(&str, &str)]) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = labels
        .iter()
        .map(|(k, v)| format!("{}=\"{}\"", k, escape(v)))
        .collect();
    parts.sort();
    format!("{{{}}}", parts.join(","))
}

fn escape(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// 把运行时指标注册表渲染为 Prometheus 文本（无标签，name 作为指标名）。
pub fn render_prometheus(reg: &Registry) -> String {
    let mut out = String::new();
    let snap = reg.snapshot();
    let mut keys: Vec<_> = snap.keys().collect();
    keys.sort();
    for k in keys {
        out.push_str(&format!("bedrock_{} {}\n", sanitize(k), snap[k]));
    }
    out
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counter_vec_render() {
        let cv = CounterVec::new("http_requests_total", "总请求数");
        cv.inc(&[("method", "GET"), ("code", "200")], 3);
        cv.inc(&[("method", "GET"), ("code", "200")], 2);
        cv.inc(&[("method", "POST"), ("code", "500")], 1);
        let out = cv.render();
        assert!(out.contains("# TYPE http_requests_total counter"));
        assert!(out.contains("http_requests_total{code=\"200\",method=\"GET\"} 5"));
        assert!(out.contains("http_requests_total{code=\"500\",method=\"POST\"} 1"));
    }

    #[test]
    fn gauge_and_escape() {
        let g = GaugeVec::new("memory_watermark", "水位");
        g.set(&[("tenant", "a\"b")], 0.75);
        let out = g.render();
        assert!(out.contains("memory_watermark{tenant=\"a\\\"b\"} 0.75"));
    }

    #[test]
    fn registry_export() {
        let reg = Registry::new();
        reg.inc("requests-total", 4);
        let out = render_prometheus(&reg);
        assert_eq!("bedrock_requests_total 4\n", out);
    }
}
