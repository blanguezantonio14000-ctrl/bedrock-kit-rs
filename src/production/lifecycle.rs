//! 优雅关闭：就绪/存活状态 + 关闭信号 + 排空计数（零额外依赖）。

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// 生命周期状态（供 K8s 探针与实际关闭共用）。
#[derive(Debug, Clone)]
pub struct ShutdownSignal {
    inner: Arc<LifecycleInner>,
}

#[derive(Debug)]
struct LifecycleInner {
    shutting_down: AtomicBool,
    in_flight: AtomicUsize,
}

impl ShutdownSignal {
    /// 新建，初始为运行中。
    pub fn new() -> Self {
        Self {
            inner: Arc::new(LifecycleInner {
                shutting_down: AtomicBool::new(false),
                in_flight: AtomicUsize::new(0),
            }),
        }
    }

    /// 触发关闭（幂等）。
    pub fn trigger(&self) {
        self.inner.shutting_down.store(true, Ordering::SeqCst);
    }

    /// 是否正在关闭。
    pub fn is_shutting_down(&self) -> bool {
        self.inner.shutting_down.load(Ordering::SeqCst)
    }

    /// 进入一个进行中的请求（关闭中返回 false，应拒绝新请求）。
    pub fn enter(&self) -> bool {
        if self.is_shutting_down() {
            return false;
        }
        self.inner.in_flight.fetch_add(1, Ordering::SeqCst);
        true
    }

    /// 离开一个进行中的请求。
    pub fn leave(&self) {
        self.inner.in_flight.fetch_sub(1, Ordering::SeqCst);
    }

    /// 当前进行中请求数。
    pub fn in_flight(&self) -> usize {
        self.inner.in_flight.load(Ordering::SeqCst)
    }

    /// 是否已排空（关闭中且无进行中请求）——可安全退出。
    pub fn is_drained(&self) -> bool {
        self.is_shutting_down() && self.in_flight() == 0
    }
}

impl Default for ShutdownSignal {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graceful_drain() {
        let s = ShutdownSignal::new();
        assert!(s.enter());
        assert_eq!(1, s.in_flight());
        s.trigger();
        assert!(s.is_shutting_down());
        assert!(!s.enter()); // 关闭中拒绝新请求
        assert!(!s.is_drained());
        s.leave();
        assert!(s.is_drained()); // 排空后可退出
    }
}
