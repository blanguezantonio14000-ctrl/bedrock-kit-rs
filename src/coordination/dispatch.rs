//! 任务分发与状态同步抽象（多实例协同）。

/// 任务分发状态：跨实例可见的任务认领状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchState {
    /// 待分发。
    Pending,
    /// 已被某实例认领。
    Claimed,
    /// 完成。
    Done,
    /// 失败/死信。
    Dead,
}

/// 实例身份：多实例协同中的 worker 标识。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceId(pub String);

impl InstanceId {
    /// 构造实例 id。
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// 任务分发槽：任务 id → 认领者 + 状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchSlot {
    /// 任务 id。
    pub task_id: i64,
    /// 认领实例。
    pub owner: Option<InstanceId>,
    /// 当前状态。
    pub state: DispatchState,
}

/// 轻量分发状态表（进程内；跨实例应接 Redis/DB，由适配层实现）。
#[derive(Debug, Default)]
pub struct DispatchTable {
    slots: std::sync::RwLock<std::collections::HashMap<i64, DispatchSlot>>,
}

impl DispatchTable {
    /// 新建空表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一个待分发任务。
    pub fn register(&self, task_id: i64) {
        self.slots.write().unwrap().insert(
            task_id,
            DispatchSlot {
                task_id,
                owner: None,
                state: DispatchState::Pending,
            },
        );
    }

    /// 认领任务：仅当 Pending 时成功。
    pub fn claim(&self, task_id: i64, who: InstanceId) -> bool {
        let mut slots = self.slots.write().unwrap();
        match slots.get_mut(&task_id) {
            Some(slot) if slot.state == DispatchState::Pending => {
                slot.owner = Some(who);
                slot.state = DispatchState::Claimed;
                true
            }
            _ => false,
        }
    }

    /// 标记完成。
    pub fn complete(&self, task_id: i64) {
        self.mark(task_id, DispatchState::Done);
    }

    /// 标记死信。
    pub fn dead(&self, task_id: i64) {
        self.mark(task_id, DispatchState::Dead);
    }

    fn mark(&self, task_id: i64, state: DispatchState) {
        if let Some(slot) = self.slots.write().unwrap().get_mut(&task_id) {
            slot.state = state;
        }
    }

    /// 读取槽状态。
    pub fn get(&self, task_id: i64) -> Option<DispatchSlot> {
        self.slots.read().unwrap().get(&task_id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claim_is_exclusive() {
        let table = DispatchTable::new();
        table.register(1);
        assert!(table.claim(1, InstanceId::new("w1")));
        assert!(!table.claim(1, InstanceId::new("w2"))); // 已被认领
        assert_eq!(Some(DispatchState::Claimed), table.get(1).map(|s| s.state));
        table.complete(1);
        assert_eq!(Some(DispatchState::Done), table.get(1).map(|s| s.state));
    }
}
