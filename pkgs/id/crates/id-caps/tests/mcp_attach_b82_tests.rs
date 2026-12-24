#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};

struct FakeResolver;

impl McpPublicationResolver for FakeResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        match target {
            "srv-a" => McpResolution::Mcp {
                endpoint: "unix:///tmp/srv-a.sock".to_owned(),
            },
            "not-mcp" => McpResolution::NotMcp,
            _ => McpResolution::Unresolved {
                reason: "not found".to_owned(),
            },
        }
    }
}

#[test]
fn attach_origin_names_and_default_removability_policy() {
    assert_eq!(AttachOrigin::Config.as_str(), "config");
    assert_eq!(AttachOrigin::Flag.as_str(), "flag");
    assert_eq!(AttachOrigin::AdminRuntime.as_str(), "admin-runtime");
    assert_eq!(AttachOrigin::FleetBoot.as_str(), "fleet-boot");

    let policy = RemovabilityPolicy::default();
    assert!(!policy.removable(AttachOrigin::Config));
    assert!(policy.removable(AttachOrigin::Flag));
    assert!(policy.removable(AttachOrigin::AdminRuntime));
    assert!(policy.removable(AttachOrigin::FleetBoot));

    let custom = policy.with(AttachOrigin::Config, true);
    assert!(custom.removable(AttachOrigin::Config));
}

#[test]
fn attach_classifies_targets_and_commits_on_tick() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let report = reg.attach(
        ["srv-a", "not-mcp", "missing", "   "],
        AttachOrigin::AdminRuntime,
        &FakeResolver,
    );
    assert_eq!(report.staged, vec!["srv-a"]);
    assert_eq!(report.not_mcp, vec!["not-mcp"]);
    assert_eq!(report.unresolved.len(), 1);
    assert_eq!(report.invalid.len(), 1);
    assert!(reg.has_staged());

    let snap = reg.begin_tick();
    assert!(!reg.has_staged());
    let att = snap.get("srv-a").unwrap();
    assert_eq!(att.endpoint, "unix:///tmp/srv-a.sock");
    assert_eq!(att.origin, AttachOrigin::AdminRuntime);
}

#[test]
fn detach_refuses_config_origin_under_default_policy() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    reg.attach(["srv-a"], AttachOrigin::Config, &FakeResolver);
    let _ = reg.begin_tick();
    assert!(reg.detach("srv-a").is_err());
    assert!(reg.detach("unknown").is_err());
}
