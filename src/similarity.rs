//! 文本相似度（零依赖，保真移植 Java `AnswerSimilarity`）。
//!
//! 双通道判定：中文按 bigram（相邻两字）集合算 Jaccard；英文/数字按词 token 算 Jaccard。
//! 两者取最大，避免中英文混排互相稀释。纯函数、确定性。

use std::collections::HashSet;

/// 疑似文本对：`(i, j, 相似度)`。
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// 第一段文本下标。
    pub i: usize,
    /// 第二段文本下标。
    pub j: usize,
    /// 相似度，取值 [0,1]。
    pub similarity: f64,
}

fn is_cjk(c: char) -> bool {
    ('\u{4e00}'..='\u{9fa5}').contains(&c)
}

fn is_alnum(c: char) -> bool {
    c.is_alphanumeric()
}

/// 计算两段文本相似度，返回 [0,1]。双空为 1.0，一空一非空为 0.0。
pub fn of(a: &str, b: &str) -> f64 {
    let sa = a.trim().to_lowercase();
    let sb = b.trim().to_lowercase();
    if sa.is_empty() && sb.is_empty() {
        return 1.0;
    }
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    jaccard(&bigrams(&sa), &bigrams(&sb)).max(jaccard(&tokens(&sa), &tokens(&sb)))
}

/// 批量检测：返回相似度达到阈值的文本对，避免调用方自己写 O(n²) 循环。
pub fn find_suspects(texts: &[&str], threshold: f64) -> Vec<Pair> {
    let mut out = Vec::new();
    for i in 0..texts.len() {
        for j in (i + 1)..texts.len() {
            let score = of(texts[i], texts[j]);
            if score >= threshold {
                out.push(Pair {
                    i,
                    j,
                    similarity: score,
                });
            }
        }
    }
    out
}

/// 中文 bigram 集合：仅对连续 CJK 串切相邻两字，单字串退化为单字。
fn bigrams(s: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut run = String::new();
    for c in s.chars().chain(std::iter::once('\0')) {
        if is_cjk(c) {
            run.push(c);
        } else {
            flush_bigrams(&run, &mut out);
            run.clear();
        }
    }
    out
}

fn flush_bigrams(run: &str, out: &mut HashSet<String>) {
    let chars: Vec<char> = run.chars().collect();
    if chars.len() == 1 {
        out.insert(run.to_string());
    } else {
        for pair in chars.windows(2) {
            out.insert(pair.iter().collect());
        }
    }
}

/// 英文/数字词 token 集合，过滤长度 1 的噪声。
fn tokens(s: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut cur = String::new();
    for c in s.chars().chain(std::iter::once('\0')) {
        if is_alnum(c) {
            cur.push(c);
        } else {
            if cur.chars().count() >= 2 {
                out.insert(cur.clone());
            }
            cur.clear();
        }
    }
    out
}

/// Jaccard 相似度：交集 / 并集，空集返回 0。
fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count();
    let union = a.union(b).count();
    inter as f64 / union as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(expected: f64, actual: f64) -> bool {
        (expected - actual).abs() < 0.001
    }

    #[test]
    fn chinese_cases() {
        assert!(near(
            1.0,
            of("数据库索引的底层原理是B加树", "数据库索引的底层原理是B加树")
        ));
        let diff = of("缓存穿透用布隆过滤器解决", "分布式锁用redis的setnx实现");
        assert!(diff < 0.3, "实际={}", diff);
        let near_case = of(
            "线程安全依靠锁和原子类保证并发正确",
            "线程安全依靠锁和原子类保证并发的准确性",
        );
        assert!(near_case >= 0.5, "实际={}", near_case);
    }

    #[test]
    fn english_and_boundaries() {
        assert!(near(
            1.0,
            of(
                "redis cache and database lock",
                "redis cache and database lock"
            )
        ));
        let diff = of("redis cache database", "kafka queue stream");
        assert!(diff < 0.2, "实际={}", diff);
        assert!(near(1.0, of("", "")));
        assert!(near(0.0, of("", "有内容")));
    }

    #[test]
    fn suspects() {
        let texts = [
            "线程安全依靠锁和原子类保证并发正确",
            "线程安全依靠锁和原子类保证并发正确",
            "缓存穿透用布隆过滤器解决",
        ];
        let s = find_suspects(&texts, 0.9);
        assert_eq!(1, s.len());
        assert_eq!(0, s[0].i);
        assert_eq!(1, s[0].j);
    }
}
