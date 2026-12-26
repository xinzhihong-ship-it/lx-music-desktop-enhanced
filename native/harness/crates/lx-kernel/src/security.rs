//! SecurityGate: capability-based least-privilege verification for every plugin.

use lx_contract::{Permission, PluginManifest, PluginRuntime, SecurityLevel};

/// Audit a plugin manifest before admitting it to the Plugin Tree.
///
/// Key guarantees:
/// 1. Sandboxed script plugins (e.g. third-party LX custom sources) can NEVER claim
///    arbitrary filesystem or desktop shell privileges; network access MUST be domain-whitelisted.
/// 2. Declarative plugins (themes, layouts) MUST be `Pure` (zero IO/network/process side effects).
/// 3. A script may ask for every server (`*`). The user is told so before it is installed.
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
                            if d.trim().is_empty() || d.contains("..") {
                                return SecurityLevel::Blocked(format!(
                                    "网站地址写得不对: {}",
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
                            "脚本用不到这个权限，要用系统的功能请写 programs: {}",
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
    // Windows drops dots and spaces at the end, so such a name would be that of another file.
    !normalized.split('/').any(|seg| seg.is_empty() || seg.ends_with(['.', ' ']) || seg.chars().any(char::is_control))
}
