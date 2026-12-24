#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};

struct StubResolver;

impl McpPublicationResolver for StubResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        match target {
            "tools/search" => McpResolution::Mcp {
                endpoint: "https://mcp.example/search".to_owned(),
            },
            "plain/doc" => McpResolution::NotMcp,
            _ => McpResolution::Unresolved {
                reason: "not found".to_owned(),
            },
        }
    }
}

#[test]
fn attach_classifies_mcp_not_mcp_unresolved_and_invalid_targets() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let report = reg.attach(
        ["tools/search", "plain/doc", "ghost/item", "   "],
        AttachOrigin::AdminRuntime,
        &StubResolver,
    );
    assert_eq!(report.staged, vec!["tools/search".to_owned()]);
    assert_eq!(report.not_mcp, vec!["plain/doc".to_owned()]);
    assert_eq!(report.unresolved.len(), 1);
    assert_eq!(report.invalid.len(), 1);
    assert!(reg.has_staged());
}

#[test]
fn begin_tick_commits_staged_entries_and_sets_list_changed() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    reg.attach(["tools/search"], AttachOrigin::AdminRuntime, &StubResolver);

    let snap1 = reg.begin_tick();
    assert!(snap1.list_changed);
    assert_eq!(
        snap1.get("tools/search").unwrap().endpoint,
        "https://mcp.example/search"
    );

    let snap2 = reg.begin_tick();
    assert!(!snap2.list_changed);
}

#[test]
fn detach_enforces_origin_removability_policy() {
    let policy = RemovabilityPolicy::default().with(AttachOrigin::FleetBoot, false);
    let mut reg = McpAttachRegistry::new(policy);
    reg.attach(["tools/search"], AttachOrigin::FleetBoot, &StubResolver);
    let _ = reg.begin_tick();

    assert_eq!(
        reg.detach("tools/search").unwrap_err(),
        McpDetachRefusal::NotRemovable {
            origin: AttachOrigin::FleetBoot,
        }
    );
    assert_eq!(
        reg.detach("missing/target").unwrap_err(),
        McpDetachRefusal::NotAttached
    );
}
