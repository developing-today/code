//! Contract tests pinning `id_caps::mcp_attach` against the
//! `WANTS_PROTOCOL.md` general MCP server attach-registry specification.
//!
//! `WANTS_PROTOCOL.md` currently has zero references to `mcp_attach`
//! (`AttachOrigin`, `RemovabilityPolicy`, `McpResolution`,
//! `McpPublicationResolver`, `McpAttachment`, `AttachReport`,
//! `McpDetachRefusal`, `McpTickSnapshot`, and `McpAttachRegistry`).
//! These tests lock the existing staging, tick-boundary application,
//! origin removability, `list_changed` edge detection, and fail-closed
//! target/endpoint validation invariants until `WANTS_PROTOCOL.md`
//! documents the general MCP attach contract.

use std::collections::BTreeSet;

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpAttachment, McpDetachRefusal, McpPublicationResolver,
    McpResolution, RemovabilityPolicy,
};
use proptest::prelude::*;

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if let Some(rest) = target.strip_prefix("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("  ep://{rest}  "),
            }
        } else if target.starts_with("blank:") {
            McpResolution::Mcp {
                endpoint: " \t\n ".to_owned(),
            }
        } else if target.starts_with("plain:") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: format!("unresolvable:{target}"),
            }
        }
    }
}

struct OverrideEndpointResolver {
    endpoint: String,
}

impl McpPublicationResolver for OverrideEndpointResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: self.endpoint.clone(),
        }
    }
}

#[test]
fn attach_origin_wire_names_display_and_default_removability_policy() {
    let expected = [
        (AttachOrigin::Config, "config", false),
        (AttachOrigin::Flag, "flag", true),
        (AttachOrigin::AdminRuntime, "admin-runtime", true),
        (AttachOrigin::FleetBoot, "fleet-boot", true),
    ];

    let default_policy = RemovabilityPolicy::default();
    let registry = McpAttachRegistry::new(default_policy.clone());
    for (origin, wire, removable) in expected {
        assert_eq!(origin.as_str(), wire);
        assert_eq!(format!("{origin}"), wire);
        assert_eq!(default_policy.removable(origin), removable);
        assert_eq!(registry.removable(origin), removable);
    }

    let custom = RemovabilityPolicy::default()
        .with(AttachOrigin::Config, true)
        .with(AttachOrigin::Flag, false)
        .with(AttachOrigin::AdminRuntime, false)
        .with(AttachOrigin::FleetBoot, false);
    assert!(custom.removable(AttachOrigin::Config));
    assert!(!custom.removable(AttachOrigin::Flag));
    assert!(!custom.removable(AttachOrigin::AdminRuntime));
    assert!(!custom.removable(AttachOrigin::FleetBoot));
}

#[test]
fn attach_partitions_every_target_in_input_order_and_trims_target_and_endpoint()
-> Result<(), String> {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let report = reg.attach(
        [
            "  mcp:alpha  ",
            "plain:doc",
            "blank:empty",
            "missing:one",
            "   ",
            "mcp:alpha",
            "mcp:beta",
        ],
        AttachOrigin::Flag,
        &PrefixResolver,
    );

    assert_eq!(report.staged, vec!["mcp:alpha", "mcp:beta"]);
    assert_eq!(report.already_attached, vec!["mcp:alpha"]);
    assert_eq!(report.not_mcp, vec!["plain:doc"]);
    assert_eq!(
        report.unresolved,
        vec![
            ("blank:empty".to_owned(), "empty MCP endpoint".to_owned()),
            (
                "missing:one".to_owned(),
                "unresolvable:missing:one".to_owned()
            ),
        ]
    );
    assert_eq!(report.invalid, vec!["   "]);
    assert!(reg.has_staged());

    let snap = reg.begin_tick();
    assert_eq!(snap.tick, 1);
    assert!(snap.list_changed);
    assert!(!reg.has_staged());
    assert_eq!(
        snap.get("mcp:alpha"),
        Some(&McpAttachment {
            target: "mcp:alpha".to_owned(),
            endpoint: "ep://alpha".to_owned(),
            origin: AttachOrigin::Flag,
        })
    );
    let beta = snap
        .get("mcp:beta")
        .ok_or_else(|| "expected mcp:beta in tick 1 snapshot".to_owned())?;
    assert_eq!(beta.endpoint, "ep://beta");
    assert_eq!(beta.origin, AttachOrigin::Flag);
    assert!(snap.get("plain:doc").is_none());
    assert!(snap.get("blank:empty").is_none());
    Ok(())
}

#[test]
fn detach_refusals_and_non_removable_config_protection_fail_closed() -> Result<(), String> {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    assert_eq!(
        reg.detach("mcp:unknown"),
        Err(McpDetachRefusal::NotAttached)
    );
    assert!(
        format!("{}", McpDetachRefusal::NotAttached).contains("no MCP is attached")
    );

    reg.attach(["mcp:cfg"], AttachOrigin::Config, &PrefixResolver);
    reg.attach(["mcp:rt"], AttachOrigin::AdminRuntime, &PrefixResolver);
    reg.begin_tick();

    // Runtime re-attach cannot overwrite a non-removable Config entry.
    let reattach = reg.attach(["  mcp:cfg  "], AttachOrigin::AdminRuntime, &PrefixResolver);
    assert_eq!(reattach.already_attached, vec!["mcp:cfg"]);
    assert!(reattach.staged.is_empty());

    let err = match reg.detach("  mcp:cfg  ") {
        Ok(()) => return Err("config entry must not be removable by default".to_owned()),
        Err(err) => err,
    };
    assert_eq!(
        err,
        McpDetachRefusal::NotRemovable {
            origin: AttachOrigin::Config,
        }
    );
    let rendered = format!("{err}");
    assert!(rendered.contains("config"));
    assert!(rendered.contains("not removable at runtime"));

    reg.detach("  mcp:rt  ")
        .map_err(|err| format!("admin-runtime detach should succeed: {err}"))?;
    let snap = reg.begin_tick();
    assert!(snap.list_changed);
    assert!(snap.get("mcp:cfg").is_some());
    assert!(snap.get("mcp:rt").is_none());
    Ok(())
}

#[test]
fn tick_snapshots_stay_isolated_and_list_changed_fires_only_on_real_diff() -> Result<(), String> {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let empty_tick = reg.begin_tick();
    assert_eq!(empty_tick.tick, 1);
    assert!(!empty_tick.list_changed);

    reg.attach(["mcp:a"], AttachOrigin::FleetBoot, &PrefixResolver);
    let snap_t2 = reg.begin_tick();
    assert_eq!(snap_t2.tick, 2);
    assert!(snap_t2.list_changed);
    assert!(snap_t2.get("mcp:a").is_some());

    // Stage attach then withdraw before tick boundary: no staged work, no list_changed.
    reg.attach(["mcp:temp"], AttachOrigin::AdminRuntime, &PrefixResolver);
    assert!(reg.has_staged());
    reg.detach("mcp:temp")
        .map_err(|err| format!("withdrawing staged attach should succeed: {err}"))?;
    assert!(!reg.has_staged());
    let snap_t3 = reg.begin_tick();
    assert_eq!(snap_t3.tick, 3);
    assert!(!snap_t3.list_changed);

    // Stage detach and re-attach with identical metadata in the same tick: net no-op.
    reg.detach("mcp:a")
        .map_err(|err| format!("detach mcp:a should succeed: {err}"))?;
    let reattach_same = reg.attach(["mcp:a"], AttachOrigin::FleetBoot, &PrefixResolver);
    assert_eq!(reattach_same.staged, vec!["mcp:a"]);
    let snap_t4 = reg.begin_tick();
    assert_eq!(snap_t4.tick, 4);
    assert!(!snap_t4.list_changed);

    // Stage detach and re-attach with a new endpoint in the same tick: real change.
    reg.detach("mcp:a")
        .map_err(|err| format!("detach mcp:a for replacement should succeed: {err}"))?;
    let replacement = OverrideEndpointResolver {
        endpoint: "ep://a-v2".to_owned(),
    };
    let reattach_new = reg.attach(["mcp:a"], AttachOrigin::AdminRuntime, &replacement);
    assert_eq!(reattach_new.staged, vec!["mcp:a"]);
    let snap_t5 = reg.begin_tick();
    assert_eq!(snap_t5.tick, 5);
    assert!(snap_t5.list_changed);
    assert_eq!(
        snap_t5.get("mcp:a").map(|entry| entry.endpoint.as_str()),
        Some("ep://a-v2")
    );
    // Earlier in-flight snapshot remains untouched.
    assert_eq!(
        snap_t2.get("mcp:a").map(|entry| entry.endpoint.as_str()),
        Some("ep://a")
    );
    Ok(())
}

fn origin_strategy() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn target_batch_strategy() -> impl Strategy<Value = Vec<String>> {
    let item = prop_oneof![
        (0u8..6).prop_map(|n| format!("mcp:w{n}")),
        (0u8..4).prop_map(|n| format!("plain:p{n}")),
        (0u8..3).prop_map(|n| format!("blank:b{n}")),
        (0u8..3).prop_map(|n| format!("ghost:g{n}")),
        Just("   ".to_owned()),
    ];
    proptest::collection::vec(item, 0..=10)
}

proptest! {
    #[test]
    fn attach_report_total_count_always_equals_input_length(
        targets in target_batch_strategy(),
        origin in origin_strategy(),
    ) {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = reg.attach(&targets, origin, &PrefixResolver);
        let accounted = report.staged.len()
            + report.already_attached.len()
            + report.not_mcp.len()
            + report.unresolved.len()
            + report.invalid.len();
        prop_assert_eq!(accounted, targets.len());

        let snap = reg.begin_tick();
        let expected_keys: BTreeSet<String> = report.staged.iter().cloned().collect();
        let actual_keys: BTreeSet<String> = snap.entries.keys().cloned().collect();
        prop_assert_eq!(actual_keys, expected_keys);
        prop_assert_eq!(snap.list_changed, !report.staged.is_empty());
    }

    #[test]
    fn policy_removability_governs_detach_outcome_for_every_origin(
        allow_cfg in any::<bool>(),
        allow_flag in any::<bool>(),
        allow_admin in any::<bool>(),
        allow_fleet in any::<bool>(),
        origin in origin_strategy(),
    ) {
        let policy = RemovabilityPolicy::default()
            .with(AttachOrigin::Config, allow_cfg)
            .with(AttachOrigin::Flag, allow_flag)
            .with(AttachOrigin::AdminRuntime, allow_admin)
            .with(AttachOrigin::FleetBoot, allow_fleet);
        let mut reg = McpAttachRegistry::new(policy.clone());
        reg.attach(["mcp:unit"], origin, &PrefixResolver);
        let before = reg.begin_tick();
        prop_assert!(before.get("mcp:unit").is_some());

        let res = reg.detach("mcp:unit");
        if policy.removable(origin) {
            prop_assert!(res.is_ok());
            let after = reg.begin_tick();
            prop_assert!(after.get("mcp:unit").is_none());
            prop_assert!(after.list_changed);
        } else {
            prop_assert_eq!(res, Err(McpDetachRefusal::NotRemovable { origin }));
            let after = reg.begin_tick();
            prop_assert!(after.get("mcp:unit").is_some());
            prop_assert!(!after.list_changed);
        }
    }
}
