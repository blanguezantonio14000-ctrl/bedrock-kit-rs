//! 租户隔离：租户上下文、资源归属校验、上下文隔离（零依赖）。

use std::collections::HashMap;
use std::sync::Arc;

/// 租户标识。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TenantId(pub String);

impl TenantId {
    /// 构造租户标识。
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// 租户上下文：一次请求中携带的租户身份与声明（claims）。
#[derive(Debug, Clone)]
pub struct TenantContext {
    /// 租户 id。
    pub tenant: TenantId,
    /// 主体 id（用户/服务账号）。
    pub subject: String,
    /// 角色列表。
    pub roles: Vec<String>,
    /// 自定义声明。
    pub claims: HashMap<String, String>,
}

impl TenantContext {
    /// 构造最小上下文。
    pub fn new(tenant: TenantId, subject: impl Into<String>) -> Self {
        Self {
            tenant,
            subject: subject.into(),
            roles: Vec::new(),
            claims: HashMap::new(),
        }
    }

    /// 添加角色（链式）。
    pub fn with_role(mut self, role: impl Into<String>) -> Self {
        self.roles.push(role.into());
        self
    }

    /// 添加声明（链式）。
    pub fn with_claim(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.claims.insert(k.into(), v.into());
        self
    }

    /// 是否拥有某角色。
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }
}

/// 资源归属标记：资源属于哪个租户。
pub trait TenantScoped {
    /// 返回该资源所属租户。
    fn owner_tenant(&self) -> &TenantId;
}

/// 租户隔离器：校验主体访问的资源是否属于其租户，防止跨租户越权。
#[derive(Debug, Clone, Default)]
pub struct TenantIsolator {
    /// 允许的跨租户访问白名单（主体 -> 可访问的租户），用于运维/审计场景。
    cross_tenant_allow: Arc<std::sync::RwLock<Vec<(String, TenantId)>>>,
}

impl TenantIsolator {
    /// 新建隔离器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 授权某主体跨租户访问指定租户（谨慎使用，仅运维/审计）。
    pub fn grant_cross_tenant(&self, subject: &str, tenant: TenantId) {
        self.cross_tenant_allow
            .write()
            .unwrap()
            .push((subject.to_string(), tenant));
    }

    /// 校验上下文是否有权访问目标租户资源。
    pub fn can_access(&self, ctx: &TenantContext, target: &TenantId) -> bool {
        if &ctx.tenant == target {
            return true;
        }
        self.cross_tenant_allow
            .read()
            .unwrap()
            .iter()
            .any(|(s, t)| s == &ctx.subject && t == target)
    }

    /// 校验带归属标记的资源。
    pub fn can_access_resource<R: TenantScoped>(&self, ctx: &TenantContext, resource: &R) -> bool {
        self.can_access(ctx, resource.owner_tenant())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Resource(TenantId);
    impl TenantScoped for Resource {
        fn owner_tenant(&self) -> &TenantId {
            &self.0
        }
    }

    #[test]
    fn context_roles_and_claims() {
        let ctx = TenantContext::new(TenantId::new("t1"), "user-1")
            .with_role("admin")
            .with_claim("dept", "hr");
        assert!(ctx.has_role("admin"));
        assert!(!ctx.has_role("guest"));
        assert_eq!(Some(&"hr".to_string()), ctx.claims.get("dept"));
    }

    #[test]
    fn tenant_isolation_blocks_cross_tenant() {
        let iso = TenantIsolator::new();
        let ctx = TenantContext::new(TenantId::new("t1"), "user-1");
        assert!(iso.can_access(&ctx, &TenantId::new("t1")));
        assert!(!iso.can_access(&ctx, &TenantId::new("t2")));
        assert!(!iso.can_access_resource(&ctx, &Resource(TenantId::new("t2"))));
    }

    #[test]
    fn cross_tenant_grant_works() {
        let iso = TenantIsolator::new();
        let ctx = TenantContext::new(TenantId::new("t1"), "auditor");
        iso.grant_cross_tenant("auditor", TenantId::new("t2"));
        assert!(iso.can_access(&ctx, &TenantId::new("t2")));
        let other = TenantContext::new(TenantId::new("t1"), "user-1");
        assert!(!iso.can_access(&other, &TenantId::new("t2")));
    }
}
