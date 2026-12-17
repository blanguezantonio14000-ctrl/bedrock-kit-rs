//! 通用文本脱敏器（零依赖，字节级扫描，保真移植 Java `SensitiveMasker`）。
//!
//! 不引入 `regex` crate：用手写的字节扫描实现同样的边界语义，编译更快、体积更小。
//! 规则与顺序与旧版一致：身份证 → 手机号 → 银行卡 → 邮箱。

/// 保留前 `head` 个、后 `tail` 个字符，中间用 `*` 填充（长度不变）。
/// 字符按字节处理（这些敏感标识均为 ASCII），对多字节 UTF-8 文本安全：
/// 只在 ASCII 数字/字母边界处截断。
fn mask_keep(raw: &str, head: usize, tail: usize) -> String {
    let n = raw.len();
    if n <= head + tail {
        return raw.to_string();
    }
    let tail = tail.min(n.saturating_sub(head));
    let mid = (n - head - tail).max(1);
    let mut out = String::with_capacity(n);
    out.push_str(&raw[..head]);
    out.extend(std::iter::repeat('*').take(mid));
    out.push_str(&raw[n - tail..]);
    out
}

/// 邮箱脱敏：首字符 + `***@` + 域名。
fn mask_email_parts(local: &str, domain: &str) -> String {
    if local.is_empty() {
        return "***@".to_string() + domain;
    }
    let first = local.chars().next().unwrap();
    let mut out = String::with_capacity(first.len_utf8() + 4 + domain.len());
    out.push(first);
    out.push_str("***@");
    out.push_str(domain);
    out
}

/// 手机号 `1[3-9]\d{9}`（前后非数字）→ 前 3 + **** + 后 4。
fn redact_phones(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if is_phone_at(b, i) {
            let seg = &s[i..i + 11];
            out.push_str(&mask_keep(seg, 3, 4));
            i += 11;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i = start + ch.len_utf8();
        }
    }
    out
}

fn digit(b: &[u8], i: usize) -> bool {
    i < b.len() && b[i].is_ascii_digit()
}

fn is_phone_at(b: &[u8], i: usize) -> bool {
    if i > 0 && digit(b, i - 1) {
        return false;
    }
    if i + 11 > b.len() {
        return false;
    }
    if b[i] != b'1' || !(b'3'..=b'9').contains(&b[i + 1]) {
        return false;
    }
    for k in 2..11 {
        if !digit(b, i + k) {
            return false;
        }
    }
    if digit(b, i + 11) {
        return false;
    }
    true
}

/// 身份证 18 位 `\d{17}[0-9Xx]`（前后非数字）→ 前 6 + 8 星 + 后 4。
fn redact_id_cards(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if is_id_at(b, i) {
            let seg = &s[i..i + 18];
            out.push_str(&mask_keep(seg, 6, 4));
            i += 18;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_id_at(b: &[u8], i: usize) -> bool {
    if i > 0 && digit(b, i - 1) {
        return false;
    }
    if i + 18 > b.len() {
        return false;
    }
    for k in 0..17 {
        if !digit(b, i + k) {
            return false;
        }
    }
    let last = b[i + 17];
    if !last.is_ascii_digit() && last != b'X' && last != b'x' {
        return false;
    }
    !digit(b, i + 18)
}

/// 银行卡 16–19 位连续数字（前后非数字）→ 前 4 + **** + 后 4。
fn redact_bank_cards(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if i > 0 && digit(b, i - 1) {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if digit(b, i) {
            let mut j = i;
            while digit(b, j) {
                j += 1;
            }
            let len = j - i;
            if (16..=19).contains(&len) {
                out.push_str(&mask_keep(&s[i..j], 4, 4));
            } else {
                out.push_str(&s[i..j]);
            }
            i = j;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_local_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_domain_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'.' || c == b'-'
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// 在位置 `i` 尝试匹配一个完整邮箱，返回 `(at 索引, 域名结束索引)`。
/// `(?<!\w)` lookbehind 作用在 **local 起点** i，而不是 `@` 前（`@` 前必是 local 末字符，恒为 \w）。
fn email_at(b: &[u8], i: usize) -> Option<(usize, usize)> {
    if i > 0 && is_word(b[i - 1]) {
        return None;
    }
    if i >= b.len() || !is_local_char(b[i]) {
        return None;
    }
    let mut j = i;
    while j < b.len() && is_local_char(b[j]) {
        j += 1;
    }
    if j >= b.len() || b[j] != b'@' {
        return None;
    }
    let at = j;
    let mut end = at + 1;
    while end < b.len() && is_domain_char(b[end]) {
        end += 1;
    }
    let domain = &b[at + 1..end];
    let dot = domain.iter().rposition(|&c| c == b'.')?;
    let tld = &domain[dot + 1..];
    if dot > 0 && tld.len() >= 2 && tld.iter().all(|c| c.is_ascii_alphabetic()) {
        Some((at, end))
    } else {
        None
    }
}

/// 邮箱 `[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}`（前非 \w）。
fn redact_emails(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if let Some((at, end)) = email_at(b, i) {
            out.push_str(&mask_email_parts(&s[i..at], &s[at + 1..end]));
            i = end;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// 对整段文本脱敏。空串原样返回。
pub fn redact(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let out = redact_id_cards(text);
    let out = redact_phones(&out);
    let out = redact_bank_cards(&out);
    redact_emails(&out)
}

/// 姓名：保留姓，其余用 `*` 代替；单字姓名原样返回；空白原样返回。
pub fn mask_name(name: &str) -> String {
    if name.trim().is_empty() {
        return name.to_string();
    }
    let n = name.trim();
    let mut chars = n.chars();
    let first = chars.next().unwrap();
    let rest = chars.count();
    if rest == 0 {
        return n.to_string();
    }
    let mut out = String::with_capacity(n.len());
    out.push(first);
    out.extend(std::iter::repeat('*').take(rest));
    out
}

/// 手机号掩码，保留前 3 后 4。
pub fn mask_phone(phone: &str) -> String {
    if phone.trim().is_empty() {
        return phone.to_string();
    }
    mask_keep(phone.trim(), 3, 4)
}

/// 邮箱掩码：首字符 + `***@` + 域名。
pub fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((local, domain)) => mask_email_parts(local, domain),
        None => email.to_string(),
    }
}

/// 是否包含任意可识别的敏感标识。
pub fn contains_sensitive(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if is_id_at(b, i) || is_phone_at(b, i) {
            return true;
        }
        // 银行卡：16–19 位连续数字段（起点前非数字）
        if digit(b, i) && (i == 0 || !digit(b, i - 1)) {
            let mut j = i;
            while digit(b, j) {
                j += 1;
            }
            if (16..=19).contains(&(j - i)) {
                return true;
            }
            i = j;
            continue;
        }
        if email_at(b, i).is_some() {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_and_email() {
        let out = redact("联系人 13800138000，邮箱 zhangsan@example.com");
        assert!(!out.contains("13800138000"));
        assert!(out.contains("138****8000"), "{}", out);
        assert!(!out.contains("zhangsan@example.com"));
        assert!(out.contains("z***@example.com"), "{}", out);
        assert!(!contains_sensitive(&out));
    }

    #[test]
    fn id_and_bank() {
        let id = "110101199001011234";
        let out = redact(&format!("身份证:{}", id));
        assert!(!out.contains(id));
        assert!(out.contains("110101********1234"), "{}", out);
        let card = "6222021234567890123"; // 19 位
        assert!(!redact(&format!("卡号 {}", card)).contains(card));
    }

    #[test]
    fn keeps_business_words_and_null_safe() {
        let text = "熟悉 Java / Spring Boot，本科学历，3 年经验";
        assert_eq!(text, redact(text));
        assert_eq!("张*", mask_name("张三"));
        assert_eq!("张", mask_name("张"));
        assert_eq!("", redact(""));
        assert_eq!("", mask_phone(""));
        assert_eq!("a***@b", mask_email("a@b")); // 与 Java 版一致：含 @ 即掩码
        assert_eq!("plain", mask_email("plain")); // 无 @ 原样
    }
}
