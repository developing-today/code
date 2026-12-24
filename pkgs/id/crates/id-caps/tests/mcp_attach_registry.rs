#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};

struct StaticResolver;

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        match target {
            "tools-a" => McpResolution::Mcp {
                endpoint: "https://mcp.example/a".to_owned(),
            },
            "plain-world" => McpResolution::NotMcp,
            _ => McpResolution::Unresolved {
                reason: "not found".to_owned(),
            },
        }
    }
}

#[test]
fn attach_registry_stages_commits_on_tick_and_enforces_removability() {
    assert_eq!(AttachOrigin::Config.as_str(), "config");
    let policy = RemovabilityPolicy::default()
        .with(AttachOrigin::FleetBoot, false)
        .with(AttachOrigin::AdminRuntime, true);
    let mut reg = McpAttachRegistry::new(policy);
    assert!(!reg.removable(AttachOrigin::FleetBoot));
    assert!(reg.removable(AttachOrigin::AdminRuntime));

    let report = reg.attach(
        ["tools-a", "plain-world", "missing-target"],
        AttachOrigin::FleetBoot,
        &StaticResolver,
    );
    assert_eq!(report.staged, vec!["tools-a".to_owned()]);
    assert_eq!(report.not_mcp, vec!["plain-world".to_owned()]);
    assert_eq!(report.unresolved.len(), 1);
    assert!(reg.has_staged());

    let snap = reg.begin_tick();
    assert!(snap.list_changed);
    assert!(snap.get("tools-a").is_some());

    let err = reg.detach("tools-a").unwrap_err();
    assert_eq!(
        err,
        McpDetachRefusal::NotRemovable {
            origin: AttachOrigin::FleetBoot,
        }
    );
    assert_eq!(
        reg.detach("never-attached"),
        Err(McpDetachRefusal::NotAttached)
    );
}
