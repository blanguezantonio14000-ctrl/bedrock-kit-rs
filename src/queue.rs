//! DB 任务队列的纯函数策略层（零依赖，保真移植 Java `TaskQueuePolicy`）。
//!
//! 状态常量、指数退避、租约判定、死信判定、错误截断集中于此，确定性可单测。
//! 存储层被抽象为 [`TaskQueueStore`] trait：本 crate 不绑定任何具体数据库/驱动，
//! 由调用方在适配层实现（契合架构图"适配层不作为强制依赖"）。

/// 默认租约秒数。
pub const DEFAULT_LEASE_SECONDS: i64 = 120;
/// 默认退避上限秒数。
pub const DEFAULT_BACKOFF_CAP_SECONDS: i64 = 300;
/// 默认最大尝试次数。
pub const DEFAULT_MAX_ATTEMPT: i32 = 5;
/// 失败原因最大长度。
pub const MAX_ERROR_LENGTH: usize = 500;

/// 任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 待领取。
    Pending,
    /// 执行中（持租约）。
    Running,
    /// 成功。
    Succeeded,
    /// 死信。
    Dead,
}

impl Status {
    /// 状态字符串表示，与旧版 DDL 取值一致。
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pending => "PENDING",
            Status::Running => "RUNNING",
            Status::Succeeded => "SUCCEEDED",
            Status::Dead => "DEAD",
        }
    }
}

/// 指数退避秒数：attempt=1 → 1，2 → 2，3 → 4 …，上限 cap_seconds。
/// attempt<=0 返回 0（立即可重试）。
pub fn backoff_seconds(attempt: i32, cap_seconds: i64) -> i64 {
    if attempt <= 0 {
        return 0;
    }
    let shift = (attempt - 1).min(30) as u32;
    let raw = 1i64 << shift;
    raw.min(cap_seconds.max(0))
}

/// 下一次可领取时间 = now + backoff_seconds(attempt, cap)。
pub fn next_retry_at(attempt: i32, now: i64, cap_seconds: i64) -> i64 {
    now.saturating_add(backoff_seconds(attempt, cap_seconds))
}

/// 下一次尝试次数是否已达到最大次数（达到即进死信）。
pub fn should_dead_letter(next_attempt: i32, max_attempt: i32) -> bool {
    max_attempt > 0 && next_attempt >= max_attempt
}

/// 租约是否已过期。lease_until 为空视为未占用，不算过期。
pub fn is_lease_expired(lease_until: Option<i64>, now: i64) -> bool {
    lease_until.map(|t| t < now).unwrap_or(false)
}

/// 是否可被领取：状态为 PENDING，等待时间已到，且租约为空或已过期。
pub fn is_claimable(
    status: Status,
    next_retry_at: i64,
    lease_until: Option<i64>,
    now: i64,
) -> bool {
    status == Status::Pending
        && next_retry_at <= now
        && lease_until.map(|t| t <= now).unwrap_or(true)
}

/// 失败原因截断，避免超长文本撑爆字段（按字符计，UTF-8 安全，空值给 "unknown"）。
pub fn safe_error(error: Option<&str>) -> String {
    match error {
        None | Some("") => "unknown".to_string(),
        Some(e) => e.chars().take(MAX_ERROR_LENGTH).collect(),
    }
}

/// 任务快照。payload / result 保持原始字符串，序列化方式由调用方决定。
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// 任务 id。
    pub id: i64,
    /// 业务幂等键。
    pub biz_key: String,
    /// 任务类型，由调用方自定义。
    pub task_type: String,
    /// 任务参数原文。
    pub payload: String,
    /// 当前状态。
    pub status: Status,
    /// 已尝试次数。
    pub attempt: i32,
    /// 最大尝试次数。
    pub max_attempt: i32,
    /// 当前领取者 worker id。
    pub lease_owner: Option<String>,
    /// 租约到期时间（unix 秒）。
    pub lease_until: Option<i64>,
    /// 下次可领取时间（unix 秒）。
    pub next_retry_at: i64,
    /// 最近失败原因。
    pub last_error: Option<String>,
    /// 成功结果原文。
    pub result: Option<String>,
}

/// DB 任务队列存储接口（适配层契约）。
///
/// 三件套语义与旧版一致：`biz_key` 唯一保证幂等入队；`lease_owner + lease_until`
/// 保证同一时刻只有一个 worker 执行；失败按 attempt 指数退避，超限转死信。
/// DB 是任务状态的唯一真相源，消息队列只做分发信号。
pub trait TaskQueueStore {
    /// 幂等入队：同 biz_key 重复调用返回已存在任务的 id，新建返回新 id。
    fn enqueue(&self, biz_key: &str, task_type: &str, payload: &str, max_attempt: i32) -> i64;

    /// 领取一个可执行任务并返回 id；无可领取任务返回 None。
    fn claim_one(&self, worker_id: &str, lease_seconds: i64, limit: usize) -> Option<i64>;

    /// 回收租约过期的 RUNNING 任务，打回 PENDING。返回回收条数。
    fn recover_expired(&self, limit: usize) -> usize;

    /// 按 id 读取任务；不存在返回 None。
    fn get(&self, task_id: i64) -> Option<Task>;

    /// 按 id + owner 读取任务，确认仍在该 worker 租约内；否则返回 None。
    fn get_for_owner(&self, task_id: i64, worker_id: &str) -> Option<Task>;

    /// 执行成功：写结果、清租约。
    fn succeed(&self, task_id: i64, worker_id: &str, result: &str);

    /// 执行失败：attempt+1、指数退避；超过上限转死信。
    fn fail(&self, task_id: i64, worker_id: &str, error: &str);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_sequence_and_cap() {
        assert_eq!(0, backoff_seconds(0, 300));
        assert_eq!(1, backoff_seconds(1, 300));
        assert_eq!(2, backoff_seconds(2, 300));
        assert_eq!(4, backoff_seconds(3, 300));
        assert_eq!(300, backoff_seconds(20, 300));
    }

    #[test]
    fn lease_and_dead_letter() {
        let now = 1_700_000_000i64;
        assert!(is_lease_expired(Some(now - 1), now));
        assert!(!is_lease_expired(Some(now + 1), now));
        assert!(!is_lease_expired(None, now));
        assert!(is_claimable(Status::Pending, now - 1, None, now));
        assert!(!is_claimable(Status::Running, now - 1, None, now));
        assert!(!is_claimable(Status::Pending, now + 1, None, now));
        assert!(should_dead_letter(5, 5));
        assert!(!should_dead_letter(4, 5));
        assert_eq!("unknown", safe_error(None));
        assert_eq!("PENDING", Status::Pending.as_str());
    }
}
