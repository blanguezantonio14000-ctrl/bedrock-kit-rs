//! 安全防护层（零依赖）：身份 / 租户隔离 / 访问控制 / 防注入 / 防重放。
//!
//! 对应架构图「安全防护层」：身份认证 / 签名校验、租户隔离 / 访问控制、
//! 请求防重放 / 防注入。本层是纯逻辑，不绑定任何传输协议或存储实现。

pub mod access;
pub mod injection;
pub mod nonce;
pub mod tenant;
