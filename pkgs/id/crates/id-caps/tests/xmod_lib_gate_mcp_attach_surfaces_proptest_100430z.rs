//! Cross-module property-based tests for `library_gate`, `mcp_attach`, and
//! `work_surfaces` (`20261224-100430z`).
//!
//! Verifies:
//! - `library_gate::check_import` acceptance when transitive requirements are
//!   satisfied and `GateSubreason::NotRequested` refusal with
//!   `IMPORT_REQUIREMENT_UNMET` diagnostics when unrequested.
//! - `McpAttachRegistry` staged-to-tick commit lifecycle, `RemovabilityPolicy`
//!   enforcement across origins, and `NotAttached` refusal on unknown targets.
//! - `WorkSurfaces::define_board` owner-only enforcement and strictly
//!   monotonic board version increments.

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::work_surfaces::{BoardDefinition, SurfaceActor, WorkSurfaces};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp-") {
            McpResolution::Mcp {
                endpoint: format!("https://mcp.example/{target}"),
            }
        } else if target.starts_with("plain-") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        }
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::FleetBoot),
        Just(AttachOrigin::AdminRuntime),
    ]
}

fn make_record(world: &str, lib: &str, req_name: &str) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: world.to_owned(),
        library_name: lib.to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:111".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: vec![ClosureEntry {
            name: lib.to_owned(),
            hash: "blake3:111".to_owned(),
        }],
        transitive_requirements: vec![PlatformRequirement {
            name: req_name.to_owned(),
            version_pin: None,
        }],
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_library_gate_accepts_satisfied_and_refuses_unrequested(
        world in "[a-z][a-z0-9_-]{1,12}",
        lib in "[a-z][a-z0-9_-]{1,12}",
        cap_idx in 0usize..128usize,
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assert!(!entries.is_empty());
        let cap_name = entries[cap_idx % entries.len()].name;
        let record = make_record(&world, &lib, cap_name);

        let satisfied = GateInputs {
            platform_surface: BTreeSet::from([cap_name.to_owned()]),
            world_requested: BTreeSet::from([cap_name.to_owned()]),
            discovered_used: BTreeSet::from([cap_name.to_owned()]),
            discovered_used_certified: true,
            require_checked: true,
        };
        let ok = check_import(&record, &PROVIDER_REGISTRY, &satisfied);
        prop_assert_eq!(ok.outcome, GateOutcome::Accepted);
        prop_assert!(ok.diagnostic.is_none());

        let unrequested = GateInputs {
            platform_surface: BTreeSet::from([cap_name.to_owned()]),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::from([cap_name.to_owned()]),
            discovered_used_certified: true,
            require_checked: true,
        };
        let refused = check_import(&record, &PROVIDER_REGISTRY, &unrequested);
        match refused.outcome {
            GateOutcome::Refused(failures) => {
                prop_assert!(
                    failures
                        .iter()
                        .any(|failure| failure.subreason == GateSubreason::NotRequested)
                );
            }
            other => {
                prop_assert!(false, "expected Refused, got {other:?}");
            }
        }
        let Some(diag) = refused.diagnostic else {
            prop_assert!(false, "refused import must include diagnostic");
            return Ok(());
        };
        prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    }

    #[test]
    fn prop_mcp_attach_stages_commits_on_tick_and_enforces_removability(
        suffix in "[a-z0-9]{1,12}",
        origin in arb_origin(),
        removable in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(origin, removable);
        let mut reg = McpAttachRegistry::new(policy);
        prop_assert_eq!(reg.removable(origin), removable);

        let mcp_target = format!("mcp-{suffix}");
        let plain_target = format!("plain-{suffix}");
        let missing_target = format!("missing-{suffix}");

        let report = reg.attach(
            [mcp_target.as_str(), plain_target.as_str(), missing_target.as_str()],
            origin,
            &PrefixResolver,
        );
        prop_assert_eq!(report.staged, vec![mcp_target.clone()]);
        prop_assert_eq!(report.not_mcp, vec![plain_target]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert!(reg.has_staged());

        let snap = reg.begin_tick();
        prop_assert!(snap.list_changed);
        prop_assert!(snap.get(&mcp_target).is_some());

        let detach_res = reg.detach(&mcp_target);
        if removable {
            prop_assert!(detach_res.is_ok());
        } else {
            prop_assert_eq!(detach_res, Err(McpDetachRefusal::NotRemovable { origin }));
        }
        prop_assert_eq!(reg.detach("never-attached"), Err(McpDetachRefusal::NotAttached));
    }

    #[test]
    fn prop_work_surfaces_board_definition_owner_only_and_monotonic_version(
        world in "[a-z][a-z0-9_-]{1,12}",
        board_name in "[a-z][a-z0-9_-]{1,12}",
        lease1 in 1u64..=86_400u64,
        lease2 in 1u64..=86_400u64,
        now in 0u64..=u64::MAX - 10,
        agent_byte in any::<u8>(),
    ) {
        let mut ws = WorkSurfaces::new(&world);
        let owner = SurfaceActor::owner("owner");
        let non_owner = SurfaceActor::agent(AgentId([agent_byte; 32]), "participant");

        let mut def = BoardDefinition::starter(&board_name);
        def.claim_lease_secs = lease1;
        prop_assert!(ws.define_board(&non_owner, def.clone(), now).is_err());

        let Ok(v1) = ws.define_board(&owner, def.clone(), now) else {
            prop_assert!(false, "owner starter board definition must succeed");
            return Ok(());
        };
        def.claim_lease_secs = lease2;
        let Ok(v2) = ws.define_board(&owner, def, now + 1) else {
            prop_assert!(false, "owner board update must succeed");
            return Ok(());
        };
        prop_assert!(v2 > v1);
    }
}
