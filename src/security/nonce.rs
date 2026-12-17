//! 请求防重放：nonce 一次性存储 + 时间窗校验（零依赖）。
//!
//! 补齐第一版签名方案里"由调用方实现"的部分：签名校验方除了验 HMAC，
//! 必须检查时间窗与 nonce 唯一性才能真正防重放。

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// 防重放结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayVerdict {
    /// 通过。
    Fresh,
    /// 时间戳超出允许窗口。
    Stale,
    /// nonce 已使用（重放）。
    Replayed,
}

/// Nonce 防重放守卫：记录已用 nonce，配合时间窗判定。
#[derive(Debug)]
pub struct NonceGuard {
    used: Mutex<HashSet<String>>,
    /// 允许的时间窗（秒），建议 ±300。
    window_secs: u64,
}

impl NonceGuard {
    /// 构造：时间窗 `window_secs` 秒。
    pub fn new(window_secs: u64) -> Self {
        Self {
            used: Mutex::new(HashSet::new()),
            window_secs,
        }
    }

    /// 当前 unix 秒。
    pub fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// 校验时间戳字符串是否在窗口内。
    pub fn is_fresh_ts(&self, ts: &str, now: u64) -> bool {
        match ts.parse::<u64>() {
            Ok(t) => t.abs_diff(now) <= self.window_secs,
            Err(_) => false,
        }
    }

    /// 判定一个请求是否可放行：先查时间窗，再原子地"检查并登记" nonce。
    pub fn check_and_mark(&self, ts: &str, nonce: &str, now: u64) -> ReplayVerdict {
        if !self.is_fresh_ts(ts, now) {
            return ReplayVerdict::Stale;
        }
        let mut used = self.used.lock().unwrap();
        if used.contains(nonce) {
            return ReplayVerdict::Replayed;
        }
        used.insert(nonce.to_string());
        ReplayVerdict::Fresh
    }

    /// 已登记 nonce 数量（便于观察内存占用）。
    pub fn used_count(&self) -> usize {
        self.used.lock().unwrap().len()
    }

    /// 清理过期 nonce（需要调用方提供各 nonce 的时间戳映射时自行实现淘汰；
    /// 本轻量版提供按数量上限整体重置的兜底，避免无限增长）。
    pub fn clear(&self) {
        self.used.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freshness_window() {
        let g = NonceGuard::new(300);
        let now = 1_700_000_000;
        assert!(g.is_fresh_ts("1700000000", now));
        assert!(g.is_fresh_ts(&(now - 300).to_string(), now));
        assert!(!g.is_fresh_ts(&(now - 301).to_string(), now));
        assert!(!g.is_fresh_ts("not-a-number", now));
    }

    #[test]
    fn replay_detection() {
        let g = NonceGuard::new(300);
        let now = NonceGuard::now();
        let ts = now.to_string();
        assert_eq!(ReplayVerdict::Fresh, g.check_and_mark(&ts, "n1", now));
        assert_eq!(ReplayVerdict::Replayed, g.check_and_mark(&ts, "n1", now));
        assert_eq!(1, g.used_count());
        assert_eq!(ReplayVerdict::Fresh, g.check_and_mark(&ts, "n2", now));
        assert_eq!(
            ReplayVerdict::Stale,
            g.check_and_mark(&(now - 400).to_string(), "n3", now)
        );
    }
}
