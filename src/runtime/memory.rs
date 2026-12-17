//! 内存管理层：内存预算/水位、资源池、大任务分片、资源隔离（零依赖）。

use std::collections::HashMap;
use std::sync::Mutex;

/// 内存预算：原子记账，超预算拒绝分配（背压），水位可查询。
///
/// 只统计"逻辑字节数"——不接管分配器，适合给大任务/缓存/缓冲区设定配额。
#[derive(Debug)]
pub struct MemoryBudget {
    state: Mutex<BudgetState>,
}

#[derive(Debug)]
struct BudgetState {
    limit: u64,
    used: u64,
    peak: u64,
}

impl MemoryBudget {
    /// 构造：总预算 `limit` 字节。
    pub fn new(limit: u64) -> Self {
        Self {
            state: Mutex::new(BudgetState {
                limit,
                used: 0,
                peak: 0,
            }),
        }
    }

    /// 尝试预留 `bytes` 字节，成功返回 true；超出预算返回 false 且不改变计数。
    pub fn try_reserve(&self, bytes: u64) -> bool {
        let mut s = self.state.lock().unwrap();
        match s.used.checked_add(bytes) {
            Some(next) if next <= s.limit => {
                s.used = next;
                s.peak = s.peak.max(next);
                true
            }
            _ => false,
        }
    }

    /// 释放 `bytes` 字节（不会低于 0）。
    pub fn release(&self, bytes: u64) {
        let mut s = self.state.lock().unwrap();
        s.used = s.used.saturating_sub(bytes);
    }

    /// (已用, 上限, 峰值)。
    pub fn stats(&self) -> (u64, u64, u64) {
        let s = self.state.lock().unwrap();
        (s.used, s.limit, s.peak)
    }

    /// 当前水位（0.0–1.0）。
    pub fn watermark(&self) -> f64 {
        let s = self.state.lock().unwrap();
        if s.limit == 0 {
            return 1.0;
        }
        s.used as f64 / s.limit as f64
    }

    /// 是否达到高水位阈值（含）。
    pub fn is_high_watermark(&self, threshold: f64) -> bool {
        self.watermark() >= threshold.clamp(0.0, 1.0)
    }
}

/// 资源池：按 key 隔离配额（资源隔离），每个 key 有独立预算。
#[derive(Debug)]
pub struct ResourcePool {
    pools: Mutex<HashMap<String, MemoryBudget>>,
    per_key_limit: u64,
}

impl ResourcePool {
    /// 构造：每个 key 的独立预算上限。
    pub fn new(per_key_limit: u64) -> Self {
        Self {
            pools: Mutex::new(HashMap::new()),
            per_key_limit,
        }
    }

    /// 在指定隔离域 `key` 中预留字节。首次访问自动创建该域的预算。
    pub fn try_reserve(&self, key: &str, bytes: u64) -> bool {
        let mut map = self.pools.lock().unwrap();
        let budget = map
            .entry(key.to_string())
            .or_insert_with(|| MemoryBudget::new(self.per_key_limit));
        budget.try_reserve(bytes)
    }

    /// 在指定隔离域释放字节；域不存在时静默忽略。
    pub fn release(&self, key: &str, bytes: u64) {
        let map = self.pools.lock().unwrap();
        if let Some(budget) = map.get(key) {
            budget.release(bytes);
        }
    }

    /// 指定域的水位；域不存在时为 0.0。
    pub fn watermark(&self, key: &str) -> f64 {
        let map = self.pools.lock().unwrap();
        map.get(key).map(|b| b.watermark()).unwrap_or(0.0)
    }
}

/// 大任务分片：把总量按 `chunk_size` 切成若干片，返回每片大小。
///
/// 纯函数，便于调用方按片流式处理，避免一次性把大任务加载进内存。
pub fn split_chunks(total: u64, chunk_size: u64) -> Vec<u64> {
    assert!(chunk_size > 0, "chunk_size 必须为正");
    if total == 0 {
        return Vec::new();
    }
    let full = total / chunk_size;
    let rem = total % chunk_size;
    let mut out = Vec::with_capacity(full as usize + usize::from(rem > 0));
    for _ in 0..full {
        out.push(chunk_size);
    }
    if rem > 0 {
        out.push(rem);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_reserve_release_and_watermark() {
        let b = MemoryBudget::new(100);
        assert!(b.try_reserve(60));
        assert!(!b.try_reserve(50)); // 超预算拒绝
        assert!(b.try_reserve(40));
        assert_eq!((100, 100, 100), b.stats());
        assert!(b.is_high_watermark(0.9));
        b.release(50);
        assert_eq!((50, 100, 100), b.stats());
        assert!(!b.is_high_watermark(0.9));
    }

    #[test]
    fn resource_isolation() {
        let pool = ResourcePool::new(10);
        assert!(pool.try_reserve("tenant-a", 10));
        assert!(!pool.try_reserve("tenant-a", 1));
        assert!(pool.try_reserve("tenant-b", 5)); // 独立域不受影响
        assert_eq!(1.0, pool.watermark("tenant-a"));
        assert_eq!(0.5, pool.watermark("tenant-b"));
    }

    #[test]
    fn chunk_splitting() {
        assert_eq!(Vec::<u64>::new(), split_chunks(0, 4));
        assert_eq!(vec![4, 4, 2], split_chunks(10, 4));
        assert_eq!(vec![3], split_chunks(3, 4));
        assert_eq!(vec![4, 4], split_chunks(8, 4));
    }
}
