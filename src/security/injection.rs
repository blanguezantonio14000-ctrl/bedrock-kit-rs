//! 请求防注入：SQL 注入 / XSS / 路径穿越 的启发式检测（零依赖）。
//!
//! 纪律：这是**纵深防御的 detectors**，不是净化器。绝不把检测通过等同于安全；
//! 参数化查询、输出编码、白名单校验仍由调用方负责。本模块只做"疑似即拦截/告警"。

/// 检测到的注入类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectionKind {
    /// SQL 注入特征。
    Sql,
    /// 跨站脚本特征。
    Xss,
    /// 路径穿越特征。
    PathTraversal,
}

/// 一条检测命中。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// 类别。
    pub kind: InjectionKind,
    /// 命中的片段（截断）。
    pub token: String,
}

fn scan_contains(input: &str, needles: &[&str], kind: InjectionKind) -> Option<Finding> {
    let lower = input.to_ascii_lowercase();
    for &n in needles {
        if lower.contains(n) {
            let at = lower.find(n).unwrap();
            let end = (at + n.len()).min(input.len());
            return Some(Finding {
                kind,
                token: input[at..end].to_string(),
            });
        }
    }
    None
}

/// 检测 SQL 注入特征（ сводка 关键字 / 注释 / 拼接引号）。
pub fn detect_sql(input: &str) -> Option<Finding> {
    const NEEDLES: &[&str] = &[
        "' or '1'='1",
        "or 1=1",
        "'; drop table",
        "union select",
        "--",
        "/*",
        "sleep(",
        "benchmark(",
        "xp_cmdshell",
    ];
    scan_contains(input, NEEDLES, InjectionKind::Sql)
}

/// 检测 XSS 特征。
pub fn detect_xss(input: &str) -> Option<Finding> {
    const NEEDLES: &[&str] = &[
        "<script",
        "javascript:",
        "onerror=",
        "onload=",
        "<iframe",
        "document.cookie",
        "eval(",
    ];
    scan_contains(input, NEEDLES, InjectionKind::Xss)
}

/// 检测路径穿越特征。
pub fn detect_path_traversal(input: &str) -> Option<Finding> {
    const NEEDLES: &[&str] = &["../", "..\\", "%2e%2e", "..%2f", "..%5c"];
    scan_contains(input, NEEDLES, InjectionKind::PathTraversal)
}

/// 全量扫描，返回所有类别的命中（每类最多一条）。
pub fn detect_all(input: &str) -> Vec<Finding> {
    [
        detect_sql(input),
        detect_xss(input),
        detect_path_traversal(input),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// 是否可疑（任一命中）。
pub fn is_suspicious(input: &str) -> bool {
    !detect_all(input).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_sql() {
        assert!(detect_sql("' OR '1'='1").is_some());
        assert!(detect_sql("admin' UNION SELECT password--").is_some());
        assert!(detect_sql("normal text").is_none());
    }

    #[test]
    fn detects_xss_and_traversal() {
        assert_eq!(
            Some(InjectionKind::Xss),
            detect_xss("<script>alert(1)</script>").map(|f| f.kind)
        );
        assert_eq!(
            Some(InjectionKind::PathTraversal),
            detect_path_traversal("../../etc/passwd").map(|f| f.kind)
        );
        assert!(detect_path_traversal("%2e%2e%2fsecret").is_some());
    }

    #[test]
    fn all_and_safe_text() {
        let findings = detect_all("'; DROP TABLE users; <script>../");
        assert_eq!(3, findings.len());
        assert!(!is_suspicious("hello world 123 中文"));
    }
}
