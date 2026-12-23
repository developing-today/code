#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};

struct FakeResolver;

impl McpPublicationResolver for FakeResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        match target {
            "mcp-ok" => McpResolution::Mcp {
                endpoint: "https://mcp.example/ok".to_owned(),
            },
            "not-mcp" => McpResolution::NotMcp,
            other => McpResolution::Unresolved {
                reason: format!("unknown {other}"),
            },
        }
    }
}

#[test]
fn attach_stages_and_commits_on_begin_tick() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let report = reg.attach(
        ["mcp-ok", "not-mcp", "missing", "   "],
        AttachOrigin::AdminRuntime,
        &FakeResolver,
    );
    assert_eq!(report.staged, vec!["mcp-ok".to_owned()]);
    assert_eq!(report.not_mcp, vec!["not-mcp".to_owned()]);
    assert_eq!(report.unresolved.len(), 1);
    assert_eq!(report.invalid.len(), 1);
    assert!(reg.has_staged());

    let snap = reg.begin_tick();
    assert!(snap.list_changed);
    assert_eq!(
        snap.get("mcp-ok").map(|a| a.endpoint.as_str()),
        Some("https://mcp.example/ok")
    );
    assert!(!reg.has_staged());
}

#[test]
fn detach_refuses_unknown_and_non_removable_origin() {
    let policy = RemovabilityPolicy::default().with(AttachOrigin::FleetBoot, false);
    let mut reg = McpAttachRegistry::new(policy);
    assert!(!reg.removable(AttachOrigin::FleetBoot));
    assert_eq!(reg.detach("absent"), Err(McpDetachRefusal::NotAttached));

    reg.attach(["mcp-ok"], AttachOrigin::FleetBoot, &FakeResolver);
    let _ = reg.begin_tick();
    assert!(matches!(
        reg.detach("mcp-ok"),
        Err(McpDetachRefusal::NotRemovable { .. })
    ));
}

#[test]
fn attach_reports_already_attached_target() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let first = reg.attach(["mcp-ok"], AttachOrigin::Config, &FakeResolver);
    assert_eq!(first.staged.len(), 1);
    let second = reg.attach(["mcp-ok"], AttachOrigin::Flag, &FakeResolver);
    assert_eq!(second.already_attached, vec!["mcp-ok".to_owned()]);
    assert!(second.staged.is_empty());
}
