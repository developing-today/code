#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};

struct StaticResolver;

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        match target {
            "world.alpha" => McpResolution::Mcp {
                endpoint: "https://mcp.example/alpha".to_owned(),
            },
            "world.plain" => McpResolution::NotMcp,
            _ => McpResolution::Unresolved {
                reason: "unknown".to_owned(),
            },
        }
    }
}

#[test]
fn attach_stages_mcp_targets_and_commits_on_begin_tick() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let report = reg.attach(
        ["world.alpha", "world.plain", "world.missing"],
        AttachOrigin::AdminRuntime,
        &StaticResolver,
    );
    assert_eq!(report.staged, vec!["world.alpha".to_owned()]);
    assert_eq!(report.not_mcp, vec!["world.plain".to_owned()]);
    assert_eq!(report.unresolved.len(), 1);
    assert!(reg.has_staged());

    let snap = reg.begin_tick();
    assert!(snap.list_changed);
    assert_eq!(
        snap.get("world.alpha").map(|a| a.endpoint.as_str()),
        Some("https://mcp.example/alpha")
    );
    assert!(!reg.has_staged());
}

#[test]
fn removability_policy_blocks_detach_for_pinned_origins() {
    let policy = RemovabilityPolicy::default().with(AttachOrigin::FleetBoot, false);
    let mut reg = McpAttachRegistry::new(policy);
    assert!(!reg.removable(AttachOrigin::FleetBoot));

    reg.attach(["world.alpha"], AttachOrigin::FleetBoot, &StaticResolver);
    let _ = reg.begin_tick();
    assert_eq!(
        reg.detach("world.alpha"),
        Err(McpDetachRefusal::NotRemovable {
            origin: AttachOrigin::FleetBoot,
        })
    );
}

#[test]
fn detaching_unattached_target_returns_not_attached() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    assert_eq!(
        reg.detach("world.alpha"),
        Err(McpDetachRefusal::NotAttached)
    );
    assert!(!AttachOrigin::Config.as_str().is_empty());
}
