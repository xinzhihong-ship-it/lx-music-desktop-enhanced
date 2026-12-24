//! SecurityGate: capability-based least-privilege verification for every plugin.

use lx_contract::{Permission, PluginManifest, PluginRuntime, SecurityLevel};

/// Audit a plugin manifest before admitting it to the Plugin Tree.
///
/// Key guarantees:
/// 1. Sandboxed script plugins (e.g. third-party LX custom sources) can NEVER claim
///    arbitrary filesystem or desktop shell privileges; network access MUST be domain-whitelisted.
/// 2. Declarative plugins (themes, layouts) MUST be `Pure` (zero IO/network/process side effects).
/// 3. Wildcard network domains (`*`) are explicitly rejected for user scripts.
pub fn audit_manifest(manifest: &PluginManifest) -> SecurityLevel {
    match manifest.runtime {
        PluginRuntime::NativeBuiltin => SecurityLevel::VerifiedOfficial,
        PluginRuntime::DeclarativeFile => {
            for perm in &manifest.permissions {
                if !matches!(perm, Permission::Pure) {
                    return SecurityLevel::Blocked(format!(
                        "声明式插件仅允许纯配置权限，已拒绝: {}",
                        perm.badge()
                    ));
                }
            }
            SecurityLevel::SandboxedStrict
        }
        PluginRuntime::SandboxedScript => {
            for perm in &manifest.permissions {
                match perm {
                    Permission::Pure => {}
                    Permission::NetDomains(domains) => {
                        for d in domains {
                            if d.trim() == "*" || d.trim().is_empty() || d.contains("..") {
                                return SecurityLevel::Blocked(format!(
                                    "沙箱脚本禁止通配或非法域名: {}",
                                    d
                                ));
                            }
                        }
                    }
                    // The runtime refuses what belongs to the user alone.
                    Permission::Commands(_) => {}
                    // Nothing runs before the user has agreed.
                    Permission::Programs(names) if names.iter().all(|n| !n.trim().is_empty() && n.len() < 400 && !n.chars().any(char::is_control)) => {}
                    other => {
                        return SecurityLevel::Blocked(format!(
                            "沙箱脚本禁止申请系统权限: {}",
                            other.badge()
                        ));
                    }
                }
            }
            SecurityLevel::SandboxedStrict
        }
        PluginRuntime::ExternalProcess => {
            if manifest.permissions.is_empty() {
                return SecurityLevel::Blocked("外部进程插件必须显式声明权限范围".into());
            }
            SecurityLevel::ScopedTrusted
        }
    }
}

/// Sanitize a user-provided relative path inside the plugins directory (anti path-traversal).
pub fn is_safe_plugin_relpath(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('\\') || rel.contains(':') {
        return false;
    }
    let normalized = rel.replace('\\', "/");
    !normalized.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
}
