//! 考试防作弊核心规则（零依赖，保真移植 TypeScript `exam-proctor-core`）。
//!
//! 边界声明：本模块只做"检测 + 留证 + 自动处置建议"，不提供物理锁定能力。
//! 物理锁定需要 Kiosk 客户端，不在通用库范围。

/// 事件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventType {
    /// 缩放异常。
    Zoom,
    /// 窗口失焦。
    Blur,
    /// 页面不可见。
    Visibility,
    /// 退出全屏。
    FullscreenExit,
    /// 粘贴。
    Paste,
    /// 复制。
    Copy,
    /// 摄像头关闭。
    CameraOff,
    /// 摄像头正常。
    CameraOk,
    /// 设备事件。
    Device,
}

/// 严重度等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// 低。
    Low,
    /// 中。
    Mid,
    /// 高。
    High,
}

/// 一条防作弊事件。
#[derive(Debug, Clone, PartialEq)]
pub struct ProctorEvent {
    /// 事件类型。
    pub event_type: EventType,
    /// 主体标识（由调用方映射业务 id）。
    pub subject_id: Option<String>,
    /// 资源标识（由调用方映射业务 id）。
    pub resource_id: Option<String>,
    /// 设备指纹。
    pub device_fingerprint: Option<String>,
    /// 附加细节。
    pub detail: Vec<(String, String)>,
    /// 严重度。
    pub severity: Severity,
    /// 帧摘要。
    pub frame_digest: Option<String>,
    /// 毫秒时间戳。
    pub ts: i64,
}

impl ProctorEvent {
    /// 构造一条仅含类型/时间/严重度的最小事件。
    pub fn new(event_type: EventType, ts: i64, severity: Severity) -> Self {
        Self {
            event_type,
            subject_id: None,
            resource_id: None,
            device_fingerprint: None,
            detail: Vec::new(),
            severity,
            frame_digest: None,
            ts,
        }
    }
}

/// 切屏次数阈值：达到即建议自动处置。
pub const AUTO_SUBMIT_SWITCH_THRESHOLD: usize = 3;

/// 缩放判定：以 1.0 为基准，超过 ±tolerance 视为异常缩放；非法/非正输入判否。
pub fn is_abnormal_zoom(scale: f64, tolerance: f64) -> bool {
    if !scale.is_finite() || scale <= 0.0 {
        return false;
    }
    (scale - 1.0).abs() > tolerance
}

/// 缩放严重度：偏离 ≤0.3 为 Mid，否则 High。
pub fn zoom_severity(scale: f64) -> Severity {
    if (scale - 1.0).abs() <= 0.3 {
        Severity::Mid
    } else {
        Severity::High
    }
}

/// 稳定设备指纹（纯字符串哈希，输出 64 位十六进制）。
///
/// 用 FNV-1a 双散列模拟，确定性、可单测，可在无 crypto 环境降级。
/// 生产高安全场景建议改用 SHA-256（本 crate 的 `sign` feature 提供实现）。
pub fn device_fingerprint(features: &str) -> String {
    let h1 = fnv1a64(features.as_bytes());
    let reversed: String = features.chars().rev().collect();
    let mut salted = reversed;
    salted.push_str("|salt");
    let h2 = fnv1a64(salted.as_bytes());
    let combined = h1.wrapping_add(h2);
    let hex = format!("{:016x}", combined);
    hex.repeat(4)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(PRIME);
    }
    h
}

/// 切屏类事件（失焦/不可见/退出全屏）。
fn is_switch(e: &ProctorEvent) -> bool {
    matches!(
        e.event_type,
        EventType::Blur | EventType::Visibility | EventType::FullscreenExit
    )
}

/// 切屏达阈值才触发自动处置建议。
pub fn should_auto_submit(events: &[ProctorEvent]) -> bool {
    events.iter().filter(|e| is_switch(e)).count() >= AUTO_SUBMIT_SWITCH_THRESHOLD
}

/// 批量上报前的去重：同类型 `window_ms` 内的重复事件合并。
pub fn dedupe_burst(events: &[ProctorEvent], window_ms: i64) -> Vec<ProctorEvent> {
    use std::collections::HashMap;
    let mut last: HashMap<EventType, i64> = HashMap::new();
    let mut out = Vec::new();
    for e in events {
        let keep = match last.get(&e.event_type) {
            Some(&last_ts) => e.ts.saturating_sub(last_ts) >= window_ms,
            None => true, // 该类型首次出现，必定保留
        };
        if keep {
            out.push(e.clone());
            last.insert(e.event_type, e.ts);
        }
    }
    out
}

/// 整体严重度：任一 High 即 High，否则任一 Mid 即 Mid，全低或空为 Low。
pub fn overall_severity(events: &[ProctorEvent]) -> Severity {
    if events.iter().any(|e| e.severity == Severity::High) {
        Severity::High
    } else if events.iter().any(|e| e.severity == Severity::Mid) {
        Severity::Mid
    } else {
        Severity::Low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: EventType, ts: i64, s: Severity) -> ProctorEvent {
        ProctorEvent::new(t, ts, s)
    }

    #[test]
    fn zoom() {
        assert!(!is_abnormal_zoom(1.0, 0.15));
        assert!(!is_abnormal_zoom(1.05, 0.15));
        assert!(is_abnormal_zoom(1.3, 0.15));
        assert!(is_abnormal_zoom(0.5, 0.15));
        assert!(!is_abnormal_zoom(f64::NAN, 0.15));
        assert_eq!(Severity::Mid, zoom_severity(1.2));
        assert_eq!(Severity::High, zoom_severity(1.8));
    }

    #[test]
    fn fingerprint_deterministic_64hex() {
        let a = device_fingerprint("ua|1920x1080|Asia/Shanghai");
        let b = device_fingerprint("ua|1920x1080|Asia/Shanghai");
        let c = device_fingerprint("different|features");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(64, a.len());
        assert!(a
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()));
    }

    #[test]
    fn auto_submit_and_dedupe() {
        let two = [
            ev(EventType::Blur, 1, Severity::Mid),
            ev(EventType::Visibility, 2, Severity::Mid),
        ];
        let three = [
            ev(EventType::Blur, 1, Severity::Mid),
            ev(EventType::Visibility, 2, Severity::Mid),
            ev(EventType::FullscreenExit, 3, Severity::Mid),
        ];
        assert!(!should_auto_submit(&two));
        assert!(should_auto_submit(&three));
        assert_eq!(3, AUTO_SUBMIT_SWITCH_THRESHOLD);

        let events = [
            ev(EventType::Blur, 1000, Severity::Mid),
            ev(EventType::Blur, 1500, Severity::Mid),
            ev(EventType::Blur, 3000, Severity::Mid),
            ev(EventType::Zoom, 3100, Severity::Mid),
        ];
        let out = dedupe_burst(&events, 1000);
        assert_eq!(3, out.len());
        assert_eq!(
            vec![1000, 3000, 3100],
            out.iter().map(|e| e.ts).collect::<Vec<_>>()
        );
    }

    #[test]
    fn severity_aggregation() {
        assert_eq!(
            Severity::Mid,
            overall_severity(&[ev(EventType::Blur, 1, Severity::Mid)])
        );
        assert_eq!(
            Severity::High,
            overall_severity(&[
                ev(EventType::Blur, 1, Severity::Mid),
                ev(EventType::Zoom, 2, Severity::High)
            ])
        );
        assert_eq!(Severity::Low, overall_severity(&[]));
    }
}
