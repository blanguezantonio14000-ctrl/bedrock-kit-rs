//! 可观测性层：指标计数、审计日志、异常告警（轻量版，零依赖）。
//!
//! 不绑定 Prometheus/OpenTelemetry SDK；这里提供可导出的纯数据结构与计数原语，
//! 由上层适配层决定导出格式（对齐架构图"适配层不作为强制依赖"）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// 计数器：并发安全的单调递增计数。
#[derive(Debug, Default)]
pub struct Counter {
    value: AtomicU64,
}

impl Counter {
    /// 新建为 0。
    pub fn new() -> Self {
        Self {
            value: AtomicU64::new(0),
        }
    }

    /// 增加 `n`。
    pub fn inc(&self, n: u64) {
        self.value.fetch_add(n, Ordering::Relaxed);
    }

    /// 增加 1。
    pub fn inc_one(&self) {
        self.inc(1);
    }

    /// 当前值。
    pub fn get(&self) -> u64 {
        self.value.load(Ordering::Relaxed)
    }
}

/// 指标注册表：按名字管理多个计数器，可导出快照。
#[derive(Debug, Default)]
pub struct Registry {
    counters: Mutex<HashMap<String, Counter>>,
}

impl Registry {
    /// 空注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 取（或创建）指定名字的计数器。
    pub fn counter(&self, name: &str) -> CounterRef<'_> {
        let mut map = self.counters.lock().unwrap();
        map.entry(name.to_string()).or_default();
        CounterRef {
            counters: &self.counters,
            name: name.to_string(),
        }
    }

    /// 便捷增加指定名字的计数。
    pub fn inc(&self, name: &str, n: u64) {
        self.counter(name).inc(n);
    }

    /// 导出快照：name → 当前值。
    pub fn snapshot(&self) -> HashMap<String, u64> {
        let map = self.counters.lock().unwrap();
        map.iter().map(|(k, v)| (k.clone(), v.get())).collect()
    }
}

/// 计数器句柄（延迟到 drop 释放注册表锁）。
#[derive(Debug)]
pub struct CounterRef<'a> {
    counters: &'a Mutex<HashMap<String, Counter>>,
    name: String,
}

impl CounterRef<'_> {
    /// 增加 `n`。
    pub fn inc(&self, n: u64) {
        let map = self.counters.lock().unwrap();
        if let Some(c) = map.get(&self.name) {
            c.inc(n);
        }
    }

    /// 当前值。
    pub fn get(&self) -> u64 {
        let map = self.counters.lock().unwrap();
        map.get(&self.name).map(|c| c.get()).unwrap_or(0)
    }
}

/// 审计日志条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRecord {
    /// unix 秒时间戳。
    pub ts: u64,
    /// 主体标识。
    pub subject: String,
    /// 动作。
    pub action: String,
    /// 结果（success/denied/error 等，由调用方定义）。
    pub outcome: String,
    /// 附加详情。
    pub detail: String,
}

/// 审计日志缓冲：环形有界，超出容量丢弃最旧记录（避免内存无限增长）。
#[derive(Debug)]
pub struct AuditLog {
    records: Mutex<Vec<AuditRecord>>,
    capacity: usize,
}

impl AuditLog {
    /// 构造：`capacity` 为最多保留的记录数。
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "capacity 必须为正");
        Self {
            records: Mutex::new(Vec::with_capacity(capacity)),
            capacity,
        }
    }

    /// 追加一条审计记录（自动打时间戳）。
    pub fn append(&self, subject: &str, action: &str, outcome: &str, detail: &str) {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut records = self.records.lock().unwrap();
        if records.len() == self.capacity {
            records.remove(0);
        }
        records.push(AuditRecord {
            ts,
            subject: subject.to_string(),
            action: action.to_string(),
            outcome: outcome.to_string(),
            detail: detail.to_string(),
        });
    }

    /// 导出当前记录快照。
    pub fn records(&self) -> Vec<AuditRecord> {
        self.records.lock().unwrap().clone()
    }
}

/// 告警级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertLevel {
    /// 提示。
    Info,
    /// 警告。
    Warn,
    /// 严重。
    Error,
}

/// 异常告警记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// 告警级别。
    pub level: AlertLevel,
    /// 告警消息。
    pub message: String,
}

/// 告警汇聚器：去重（同消息只记一次）+ 按级别统计。
#[derive(Debug, Default)]
pub struct AlertSink {
    alerts: Mutex<Vec<Alert>>,
}

impl AlertSink {
    /// 空汇聚器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 上报一条告警；同消息已存在则不重复记录。
    pub fn raise(&self, level: AlertLevel, message: &str) {
        let mut alerts = self.alerts.lock().unwrap();
        if alerts.iter().any(|a| a.message == message) {
            return;
        }
        alerts.push(Alert {
            level,
            message: message.to_string(),
        });
    }

    /// 当前告警列表。
    pub fn alerts(&self) -> Vec<Alert> {
        self.alerts.lock().unwrap().clone()
    }

    /// 指定级别及以上的告警数。
    pub fn count_at_least(&self, level: AlertLevel) -> usize {
        self.alerts
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.level >= level)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counter_and_registry() {
        let c = Counter::new();
        c.inc_one();
        c.inc(4);
        assert_eq!(5, c.get());

        let reg = Registry::new();
        reg.inc("requests", 3);
        reg.inc("errors", 1);
        reg.inc("requests", 2);
        let snap = reg.snapshot();
        assert_eq!(Some(&5), snap.get("requests"));
        assert_eq!(Some(&1), snap.get("errors"));
    }

    #[test]
    fn audit_log_ring_buffer() {
        let log = AuditLog::new(2);
        log.append("u1", "login", "success", "");
        log.append("u2", "login", "denied", "bad pwd");
        log.append("u3", "login", "success", "");
        let records = log.records();
        assert_eq!(2, records.len());
        assert_eq!("u2", records[0].subject); // 最早的被丢弃
        assert_eq!("u3", records[1].subject);
    }

    #[test]
    fn alert_dedupe_and_level() {
        let sink = AlertSink::new();
        sink.raise(AlertLevel::Warn, "high memory");
        sink.raise(AlertLevel::Warn, "high memory"); // 去重
        sink.raise(AlertLevel::Error, "dead letter");
        assert_eq!(2, sink.alerts().len());
        assert_eq!(1, sink.count_at_least(AlertLevel::Error));
        assert_eq!(2, sink.count_at_least(AlertLevel::Warn));
    }
}
