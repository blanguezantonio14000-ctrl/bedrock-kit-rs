//! 调度执行层：有界 Worker 池、任务取消信号、有界队列、优先级（零依赖）。

use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// 任务取消信号：多个持有者共享，`cancel()` 后所有观察者可见。
#[derive(Debug, Clone)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    /// 构造一个未取消的令牌。
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 触发取消（幂等）。
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// 是否已被取消。
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

/// 带优先级的任务项。优先级数值越大越先出队。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prioritized<T> {
    /// 优先级（越大越高）。
    pub priority: i32,
    /// 序号，用于同优先级下 FIFO（序号小者先出）。
    pub seq: u64,
    /// 负载。
    pub payload: T,
}

impl<T: Eq> PartialOrd for Prioritized<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<T: Eq> Ord for Prioritized<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // BinaryHeap 是最大堆：先比优先级（大者先），同优先级比序号（小者先 → 取反）
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

/// 有界优先队列：容量满时 `push` 返回 Err（背压），不静默丢弃。
#[derive(Debug)]
pub struct BoundedPriorityQueue<T> {
    heap: BinaryHeap<Prioritized<T>>,
    capacity: usize,
    seq: u64,
}

impl<T: Eq> BoundedPriorityQueue<T> {
    /// 构造指定容量的有界队列。
    pub fn new(capacity: usize) -> Self {
        Self {
            heap: BinaryHeap::new(),
            capacity,
            seq: 0,
        }
    }

    /// 入队；队列已满返回原任务（背压信号）。
    pub fn push(&mut self, priority: i32, payload: T) -> Result<(), T> {
        if self.heap.len() >= self.capacity {
            return Err(payload);
        }
        self.heap.push(Prioritized {
            priority,
            seq: self.seq,
            payload,
        });
        self.seq = self.seq.wrapping_add(1);
        Ok(())
    }

    /// 出队最高优先级任务。
    pub fn pop(&mut self) -> Option<Prioritized<T>> {
        self.heap.pop()
    }

    /// 当前长度。
    pub fn len(&self) -> usize {
        self.heap.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }
}

/// Worker 池状态（仅统计，实际任务执行由调用方驱动，避免引入线程与通道依赖）。
#[derive(Debug, Default)]
struct PoolState {
    active: usize,
    limit: usize,
    completed: u64,
}

/// 有界 Worker 池：控制并发执行数量，配合 [`CancellationToken`] 做任务取消。
///
/// 本类型只做"槽位记账"，不自行 spawn 线程：`start`/`finish` 由调用方在执行体
/// 开始/结束时调用。这样保持零依赖、零后台线程，便于嵌入任意运行时（tokio/线程/裸循环）。
#[derive(Debug)]
pub struct WorkerPool {
    state: Mutex<PoolState>,
}

impl WorkerPool {
    /// 构造：`limit` 为最大并发数。
    pub fn new(limit: usize) -> Self {
        assert!(limit > 0, "limit 必须为正");
        Self {
            state: Mutex::new(PoolState {
                active: 0,
                limit,
                completed: 0,
            }),
        }
    }

    /// 尝试占用一个 worker 槽；已满返回 false。
    pub fn start(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.active < s.limit {
            s.active += 1;
            true
        } else {
            false
        }
    }

    /// 归还 worker 槽并累计完成数。
    pub fn finish(&self) {
        let mut s = self.state.lock().unwrap();
        if s.active > 0 {
            s.active -= 1;
        }
        s.completed += 1;
    }

    /// (活跃数, 上限, 累计完成数)。
    pub fn stats(&self) -> (usize, usize, u64) {
        let s = self.state.lock().unwrap();
        (s.active, s.limit, s.completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_token() {
        let t = CancellationToken::new();
        let clone = t.clone();
        assert!(!t.is_cancelled());
        clone.cancel();
        assert!(t.is_cancelled());
    }

    #[test]
    fn priority_queue_order_and_backpressure() {
        let mut q = BoundedPriorityQueue::new(3);
        assert_eq!(Ok(()), q.push(1, "low"));
        assert_eq!(Ok(()), q.push(9, "high"));
        assert_eq!(Ok(()), q.push(5, "mid"));
        assert_eq!(Err("overflow"), q.push(10, "overflow"));
        assert_eq!("high", q.pop().unwrap().payload);
        assert_eq!("mid", q.pop().unwrap().payload);
        assert_eq!("low", q.pop().unwrap().payload);
        assert!(q.is_empty());
    }

    #[test]
    fn same_priority_fifo() {
        let mut q = BoundedPriorityQueue::new(4);
        q.push(1, "first").unwrap();
        q.push(1, "second").unwrap();
        assert_eq!("first", q.pop().unwrap().payload);
        assert_eq!("second", q.pop().unwrap().payload);
    }

    #[test]
    fn worker_pool_slots() {
        let pool = WorkerPool::new(2);
        assert!(pool.start());
        assert!(pool.start());
        assert!(!pool.start());
        assert_eq!((2, 2, 0), pool.stats());
        pool.finish();
        assert!(pool.start()); // 归还一个后可再次占用
        assert_eq!((2, 2, 1), pool.stats());
        pool.finish();
        pool.finish();
        assert_eq!((0, 2, 3), pool.stats());
    }
}
