//! 流量控制层：全局/租户限流、并发配额、背压、超时熔断（零依赖）。

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 令牌桶：按固定速率补充令牌，单次消耗 `n` 个。
///
/// 纯状态结构，不依赖定时器线程——补充在每次调用时按经过时间惰性计算。
#[derive(Debug)]
pub struct TokenBucket {
    capacity: f64,
    tokens: f64,
    refill_per_sec: f64,
    last: Instant,
}

impl TokenBucket {
    /// 构造令牌桶：容量 `capacity`，每秒补充 `refill_per_sec` 个。
    pub fn new(capacity: f64, refill_per_sec: f64) -> Self {
        assert!(capacity > 0.0, "capacity 必须为正");
        // refill 速率允许为 0（一次性配额桶），但不允许为负或非有限值
        assert!(
            refill_per_sec >= 0.0 && refill_per_sec.is_finite(),
            "refill_per_sec 不能为负或 NaN"
        );
        Self {
            capacity,
            tokens: capacity,
            refill_per_sec,
            last: Instant::now(),
        }
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        self.last = now;
    }

    /// 尝试消耗 `n` 个令牌，成功返回 true；不足则 false 且不扣减。
    pub fn try_consume(&mut self, n: f64) -> bool {
        let now = Instant::now();
        self.refill(now);
        if self.tokens >= n {
            self.tokens -= n;
            true
        } else {
            false
        }
    }

    /// 当前可用令牌数（会先按当前时间补充）。
    pub fn available(&mut self) -> f64 {
        let now = Instant::now();
        self.refill(now);
        self.tokens
    }
}

/// 多租户限流器：每个租户一个独立令牌桶，另设全局桶。
///
/// 锁粒度为整个表，适合租户数中等的嵌入场景；超大规模应换成分片或外部适配层。
#[derive(Debug)]
pub struct TenantLimiter {
    global: Mutex<TokenBucket>,
    per_tenant: Mutex<HashMap<String, TokenBucket>>,
    tenant_capacity: f64,
    tenant_refill: f64,
}

impl TenantLimiter {
    /// 构造：全局桶容量/速率 + 每租户桶容量/速率。
    pub fn new(
        global_capacity: f64,
        global_refill: f64,
        tenant_capacity: f64,
        tenant_refill: f64,
    ) -> Self {
        Self {
            global: Mutex::new(TokenBucket::new(global_capacity, global_refill)),
            per_tenant: Mutex::new(HashMap::new()),
            tenant_capacity,
            tenant_refill,
        }
    }

    /// 该租户是否获准一次请求：先过全局桶，再过租户桶。
    /// 任一桶拒绝即返回 false（且全局桶已扣减——调用方应视作一次真实请求）。
    pub fn allow(&self, tenant: &str) -> bool {
        let global_ok = self.global.lock().unwrap().try_consume(1.0);
        if !global_ok {
            return false;
        }
        let mut map = self.per_tenant.lock().unwrap();
        let bucket = map
            .entry(tenant.to_string())
            .or_insert_with(|| TokenBucket::new(self.tenant_capacity, self.tenant_refill));
        bucket.try_consume(1.0)
    }
}

/// 并发配额（信号量）：限制同时执行的工作数量，超限即背压（拒绝）。
#[derive(Debug)]
pub struct ConcurrencyQuota {
    state: Mutex<QuotaState>,
}

#[derive(Debug)]
struct QuotaState {
    in_flight: usize,
    limit: usize,
}

impl ConcurrencyQuota {
    /// 构造并发上限。
    pub fn new(limit: usize) -> Self {
        assert!(limit > 0, "limit 必须为正");
        Self {
            state: Mutex::new(QuotaState {
                in_flight: 0,
                limit,
            }),
        }
    }

    /// 尝试占用一个并发槽，成功返回 true；已满返回 false（背压信号）。
    pub fn acquire(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.in_flight < s.limit {
            s.in_flight += 1;
            true
        } else {
            false
        }
    }

    /// 归还一个并发槽。
    pub fn release(&self) {
        let mut s = self.state.lock().unwrap();
        if s.in_flight > 0 {
            s.in_flight -= 1;
        }
    }

    /// 当前占用数。
    pub fn in_flight(&self) -> usize {
        self.state.lock().unwrap().in_flight
    }
}

/// 超时控制：包装一个截止时间，超时后 `expired()` 为真。
#[derive(Debug, Clone, Copy)]
pub struct Deadline {
    deadline: Instant,
}

impl Deadline {
    /// 从当前时刻起 `dur` 后到期。
    pub fn after(dur: Duration) -> Self {
        Self {
            deadline: Instant::now() + dur,
        }
    }

    /// 是否已到期。
    pub fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }

    /// 剩余时间；已到期返回零。
    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

/// 熔断器：连续失败达阈值后进入熔断（Open），冷却期后半开试探。
#[derive(Debug)]
pub struct CircuitBreaker {
    state: Mutex<BreakerState>,
    failure_threshold: u32,
    cooldown: Duration,
}

#[derive(Debug)]
struct BreakerState {
    failures: u32,
    open_at: Option<Instant>,
}

impl CircuitBreaker {
    /// 构造：连续失败 `failure_threshold` 次熔断，冷却 `cooldown` 后半开。
    pub fn new(failure_threshold: u32, cooldown: Duration) -> Self {
        Self {
            state: Mutex::new(BreakerState {
                failures: 0,
                open_at: None,
            }),
            failure_threshold,
            cooldown,
        }
    }

    /// 当前是否允许请求：Open 且未过冷却期则拒绝。
    pub fn allows(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if let Some(open_at) = s.open_at {
            if open_at.elapsed() >= self.cooldown {
                // 半开：清空计数，放一个请求试探
                s.open_at = None;
                s.failures = 0;
                return true;
            }
            return false;
        }
        true
    }

    /// 记录一次成功：清零失败计数。
    pub fn record_success(&self) {
        let mut s = self.state.lock().unwrap();
        s.failures = 0;
        s.open_at = None;
    }

    /// 记录一次失败：达阈值进入熔断。
    pub fn record_failure(&self) {
        let mut s = self.state.lock().unwrap();
        s.failures += 1;
        if s.failures >= self.failure_threshold && s.open_at.is_none() {
            s.open_at = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;

    #[test]
    fn token_bucket_basic() {
        let mut b = TokenBucket::new(2.0, 0.0);
        assert!(b.try_consume(1.0));
        assert!(b.try_consume(1.0));
        assert!(!b.try_consume(1.0));
    }

    #[test]
    fn token_bucket_refills() {
        let mut b = TokenBucket::new(1.0, 100.0);
        assert!(b.try_consume(1.0));
        assert!(!b.try_consume(1.0));
        sleep(Duration::from_millis(20));
        assert!(b.try_consume(1.0));
    }

    #[test]
    fn tenant_isolation() {
        let limiter = TenantLimiter::new(100.0, 100.0, 1.0, 0.0);
        assert!(limiter.allow("a"));
        assert!(!limiter.allow("a"));
        assert!(limiter.allow("b"));
    }

    #[test]
    fn quota_and_deadline() {
        let q = ConcurrencyQuota::new(1);
        assert!(q.acquire());
        assert!(!q.acquire());
        q.release();
        assert!(q.acquire());

        let d = Deadline::after(Duration::from_millis(10));
        assert!(!d.expired());
        sleep(Duration::from_millis(20));
        assert!(d.expired());
    }

    #[test]
    fn circuit_breaker_opens_and_half_opens() {
        let cb = CircuitBreaker::new(2, Duration::from_millis(10));
        assert!(cb.allows());
        cb.record_failure();
        cb.record_failure();
        assert!(!cb.allows());
        sleep(Duration::from_millis(20));
        assert!(cb.allows());
        cb.record_success();
        assert!(cb.allows());
    }
}
