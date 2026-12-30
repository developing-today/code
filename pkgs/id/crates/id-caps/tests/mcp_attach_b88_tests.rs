#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};

struct StubResolver;

impl McpPublicationResolver for StubResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        match target {
            "srv/alpha" => McpResolution::Mcp {
                endpoint: "http://127.0.0.1:8080/mcp".to_owned(),
            },
            "srv/plain" => McpResolution::NotMcp,
            _ => McpResolution::Unresolved {
                reason: "not found".to_owned(),
            },
        }
    }
}

#[test]
fn attach_origin_strings_and_removability_policy_builder() {
    assert_eq!(AttachOrigin::Config.as_str(), "config");
    assert_eq!(AttachOrigin::Flag.as_str(), "flag");
    assert_eq!(AttachOrigin::AdminRuntime.as_str(), "admin-runtime");
    assert_eq!(AttachOrigin::FleetBoot.as_str(), "fleet-boot");

    let policy = RemovabilityPolicy::default()
        .with(AttachOrigin::Config, false)
        .with(AttachOrigin::AdminRuntime, true);
    assert!(!policy.removable(AttachOrigin::Config));
    assert!(policy.removable(AttachOrigin::AdminRuntime));
}

#[test]
fn attach_classifies_staged_invalid_not_mcp_and_unresolved() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let report = reg.attach(
        ["srv/alpha", "  ", "srv/plain", "srv/missing"],
        AttachOrigin::AdminRuntime,
        &StubResolver,
    );

    assert_eq!(report.staged, vec!["srv/alpha".to_owned()]);
    assert_eq!(report.invalid, vec!["  ".to_owned()]);
    assert_eq!(report.not_mcp, vec!["srv/plain".to_owned()]);
    assert_eq!(report.unresolved.len(), 1);
    assert!(reg.has_staged());

    let snap = reg.begin_tick();
    assert!(!reg.has_staged());
    let entry = snap.get("srv/alpha").unwrap();
    assert_eq!(entry.endpoint, "http://127.0.0.1:8080/mcp");
}

#[test]
fn detach_enforces_removability_policy_and_not_attached_refusal() {
    let policy = RemovabilityPolicy::default().with(AttachOrigin::Config, false);
    let mut reg = McpAttachRegistry::new(policy);

    assert_eq!(reg.detach("srv/alpha"), Err(McpDetachRefusal::NotAttached));

    reg.attach(["srv/alpha"], AttachOrigin::Config, &StubResolver);
    reg.begin_tick();
    assert_eq!(
        reg.detach("srv/alpha"),
        Err(McpDetachRefusal::NotRemovable {
            origin: AttachOrigin::Config
        })
    );
}
