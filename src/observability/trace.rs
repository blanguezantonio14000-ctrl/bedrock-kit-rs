//! 链路追踪上下文：TraceId / SpanId / W3C traceparent 解析与生成（零额外依赖）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// 16 字节追踪 id。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceId(pub [u8; 16]);

impl TraceId {
    /// 生成新的追踪 id（时间戳 + 计数器 + pid 混合，非密码学随机）。
    pub fn generate() -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let c = COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&now.to_be_bytes());
        bytes[8..].copy_from_slice(&(c ^ (std::process::id() as u64)).to_be_bytes());
        Self(bytes)
    }

    /// 解析 32 位十六进制 trace id。
    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != 32 {
            return None;
        }
        let mut bytes = [0u8; 16];
        for i in 0..16 {
            bytes[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(bytes))
    }

    /// 32 位小写十六进制。
    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{:02x}", b)).collect()
    }
}

/// 链路追踪上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceContext {
    /// 追踪 id。
    pub trace_id: TraceId,
    /// span id（8 字节十六进制）。
    pub span_id: String,
}

impl TraceContext {
    /// 新建上下文（生成新 trace id 与 span id）。
    pub fn new() -> Self {
        let trace_id = TraceId::generate();
        let span = COUNTER.fetch_add(1, Ordering::Relaxed);
        Self {
            trace_id,
            span_id: format!("{:016x}", span),
        }
    }

    /// 从 W3C `traceparent` 头解析：`00-<traceid>-<spanid>-<flags>`。
    pub fn from_traceparent(header: &str) -> Option<Self> {
        let parts: Vec<&str> = header.trim().split('-').collect();
        if parts.len() != 4 || parts[0] != "00" {
            return None;
        }
        let trace_id = TraceId::from_hex(parts[1])?;
        if parts[2].len() != 16 {
            return None;
        }
        u64::from_str_radix(parts[2], 16).ok()?;
        Some(Self {
            trace_id,
            span_id: parts[2].to_string(),
        })
    }

    /// 导出为 W3C traceparent。
    pub fn to_traceparent(&self) -> String {
        format!("00-{}-{}-01", self.trace_id.to_hex(), self.span_id)
    }
}

impl Default for TraceContext {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_id_hex_roundtrip() {
        let id = TraceId::generate();
        let hex = id.to_hex();
        assert_eq!(32, hex.len());
        assert_eq!(Some(id), TraceId::from_hex(&hex));
        assert_eq!(None, TraceId::from_hex("xyz"));
    }

    #[test]
    fn traceparent_roundtrip() {
        let ctx = TraceContext::new();
        let tp = ctx.to_traceparent();
        let parsed = TraceContext::from_traceparent(&tp).unwrap();
        assert_eq!(ctx.trace_id, parsed.trace_id);
        assert_eq!(ctx.span_id, parsed.span_id);
        assert_eq!(None, TraceContext::from_traceparent("bad-header"));
    }
}
