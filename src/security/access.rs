//! 访问控制：RBAC（角色）+ 简单 ABAC（属性条件），零依赖。

use crate::security::tenant::TenantContext;
use std::collections::HashMap;
use std::sync::RwLock;

/// 访问决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// 允许。
    Allow,
    /// 拒绝。
    Deny,
}

/// 策略：角色 + 属性条件。
#[derive(Debug, Clone)]
pub struct Policy {
    /// 允许的角色（任一命中即可）。
    pub allow_roles: Vec<String>,
    /// 要求的声明（全部满足），如 tier=pro。
    pub require_claims: HashMap<String, String>,
}

impl Policy {
    /// 只要指定角色。
    pub fn role(role: impl Into<String>) -> Self {
        Self {
            allow_roles: vec![role.into()],
            require_claims: HashMap::new(),
        }
    }

    /// 要求指定声明键值。
    pub fn with_claim(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.require_claims.insert(k.into(), v.into());
        self
    }
}

/// 策略注册表：资源/动作 -> 策略。默认拒绝（未配置即 Deny）。
#[derive(Debug, Default)]
pub struct AccessController {
    policies: RwLock<HashMap<(String, String), Policy>>,
}

impl AccessController {
    /// 空控制器（默认全拒绝）。
    pub fn new() -> Self {
        Self::default()
    }

    /// 为资源上的动作设置策略。
    pub fn set_policy(&self, resource: &str, action: &str, policy: Policy) {
        self.policies
            .write()
            .unwrap()
            .insert((resource.to_string(), action.to_string()), policy);
    }

    /// 决策：无匹配策略 -> Deny；角色任一命中且声明全部满足 -> Allow。
    pub fn decide(&self, ctx: &TenantContext, resource: &str, action: &str) -> Decision {
        let map = self.policies.read().unwrap();
        match map.get(&(resource.to_string(), action.to_string())) {
            None => Decision::Deny,
            Some(p) => {
                let role_ok =
                    p.allow_roles.is_empty() || p.allow_roles.iter().any(|r| ctx.has_role(r));
                let claim_ok = p
                    .require_claims
                    .iter()
                    .all(|(k, v)| ctx.claims.get(k) == Some(v));
                if role_ok && claim_ok {
                    Decision::Allow
                } else {
                    Decision::Deny
                }
            }
        }
    }

    /// 是否允许。
    pub fn is_allowed(&self, ctx: &TenantContext, resource: &str, action: &str) -> bool {
        self.decide(ctx, resource, action) == Decision::Allow
    }

    /// 是否配置了任意策略（用于"未配置时退化为仅租户隔离"的判定）。
    pub fn has_any_policy(&self) -> bool {
        !self.policies.read().unwrap().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::tenant::TenantId;

    #[test]
    fn default_deny() {
        let ac = AccessController::new();
        let ctx = TenantContext::new(TenantId::new("t1"), "u1");
        assert_eq!(Decision::Deny, ac.decide(&ctx, "doc", "read"));
    }

    #[test]
    fn role_and_abac() {
        let ac = AccessController::new();
        ac.set_policy("doc", "read", Policy::role("reader"));
        ac.set_policy(
            "doc",
            "delete",
            Policy::role("admin").with_claim("tier", "pro"),
        );

        let admin_pro = TenantContext::new(TenantId::new("t1"), "u1")
            .with_role("admin")
            .with_claim("tier", "pro");
        assert!(ac.is_allowed(&admin_pro, "doc", "delete"));
        assert!(!ac.is_allowed(&admin_pro, "doc", "read")); // 无 reader 角色

        let reader_free = TenantContext::new(TenantId::new("t1"), "u2").with_role("reader");
        assert!(ac.is_allowed(&reader_free, "doc", "read"));
        assert!(!ac.is_allowed(&reader_free, "doc", "delete"));
    }
}
