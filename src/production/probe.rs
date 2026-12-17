//! K8s 探针：liveness / readiness / startup 状态管理（零额外依赖）。

use crate::production::lifecycle::ShutdownSignal;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 探针状态。
#[derive(Debug, Clone)]
pub struct ProbeState {
    live: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    lifecycle: ShutdownSignal,
}

impl ProbeState {
    /// 新建：存活=true，就绪=false（等待 startup 完成）。
    pub fn new(lifecycle: ShutdownSignal) -> Self {
        Self {
            live: Arc::new(AtomicBool::new(true)),
            ready: Arc::new(AtomicBool::new(false)),
            lifecycle,
        }
    }

    /// 标记启动完成，就绪=true。
    pub fn mark_ready(&self) {
        self.ready.store(true, Ordering::SeqCst);
    }

    /// 标记未就绪（如依赖断开）。
    pub fn mark_not_ready(&self) {
        self.ready.store(false, Ordering::SeqCst);
    }

    /// 标记失活（不可恢复，应重启）。
    pub fn mark_dead(&self) {
        self.live.store(false, Ordering::SeqCst);
    }

    /// liveness 探针：存活且未在关闭。
    pub fn is_alive(&self) -> bool {
        self.live.load(Ordering::SeqCst) && !self.lifecycle.is_shutting_down()
    }

    /// readiness 探针：就绪、存活且未在关闭。
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst) && self.is_alive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_transitions() {
        let life = ShutdownSignal::new();
        let p = ProbeState::new(life.clone());
        assert!(p.is_alive());
        assert!(!p.is_ready()); // 启动中未就绪
        p.mark_ready();
        assert!(p.is_ready());
        p.mark_not_ready();
        assert!(!p.is_ready());
        p.mark_ready();
        life.trigger();
        assert!(!p.is_alive()); // 关闭中不存活
        assert!(!p.is_ready());
    }
}
