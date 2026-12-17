//! 配置中心：环境变量 + 配置文件分层加载（环境变量优先），零额外依赖。

use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;

/// 分层配置中心：defaults < 文件 < 环境变量。
#[derive(Debug, Default)]
pub struct ConfigCenter {
    values: RwLock<HashMap<String, String>>,
}

impl ConfigCenter {
    /// 新建空配置。
    pub fn new() -> Self {
        Self::default()
    }

    /// 从键值对载入默认值（最低优先级，已存在的键不覆盖）。
    pub fn load_defaults(&self, pairs: &[(&str, &str)]) {
        let mut map = self.values.write().unwrap();
        for (k, v) in pairs {
            map.entry(k.to_string()).or_insert(v.to_string());
        }
    }

    /// 从简单 `key=value` 文件载入（`#` 开头为注释）。
    pub fn load_file(&self, path: impl AsRef<Path>) -> Result<usize, std::io::Error> {
        let content = std::fs::read_to_string(path)?;
        let mut map = self.values.write().unwrap();
        let mut n = 0;
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
                n += 1;
            }
        }
        Ok(n)
    }

    /// 从环境变量载入指定前缀的变量（去掉前缀、转小写、下划线转点号作为键）。
    pub fn load_env(&self, prefix: &str) {
        let mut map = self.values.write().unwrap();
        for (k, v) in std::env::vars() {
            if let Some(rest) = k.strip_prefix(prefix) {
                let key = rest.to_lowercase().replace('_', ".");
                map.insert(key, v);
            }
        }
    }

    /// 读取配置值。
    pub fn get(&self, key: &str) -> Option<String> {
        self.values.read().unwrap().get(key).cloned()
    }

    /// 读取配置值，不存在时返回默认值。
    pub fn get_or(&self, key: &str, default: &str) -> String {
        self.get(key).unwrap_or_else(|| default.to_string())
    }

    /// 读取整数配置，解析失败返回默认值。
    pub fn get_u64_or(&self, key: &str, default: u64) -> u64 {
        self.get(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /// 快照。
    pub fn snapshot(&self) -> HashMap<String, String> {
        self.values.read().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layered_config() {
        let c = ConfigCenter::new();
        c.load_defaults(&[("port", "8080"), ("tls", "false")]);
        assert_eq!("8080", c.get_or("port", "0"));
        assert_eq!(9090, c.get_u64_or("missing", 9090));
        assert_eq!(0, c.get_u64_or("tls", 0)); // 非数字回退默认
        assert!(c.get("nope").is_none());
    }

    #[test]
    fn file_config() {
        let dir = std::env::temp_dir().join(format!("bk-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("app.conf");
        std::fs::write(&p, "# comment\nport=7070\ntls=true\n").unwrap();
        let c = ConfigCenter::new();
        assert_eq!(2, c.load_file(&p).unwrap());
        assert_eq!("7070", c.get_or("port", "0"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
