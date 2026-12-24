//! Property-based tests for `library_attach`, `role_config`, and `library_gate`.
//!
//! Covers semver parsing/display round-trips and attachment capability-widening
//! guards, role configuration validation and versioned audit trails, and
//! compile-time import gate fail-closed checks.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
    StateWriteRefusal,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_resolution::{
    ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, QuotaClass, Replenishment, ReviewPolicy, RoleConfigError,
    RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn library_version_parse_display_roundtrip_and_invalid_rejection(
        major in any::<u64>(),
        minor in any::<u64>(),
        patch in any::<u64>(),
        bad_suffix in "[a-zA-Z_-]{1,8}",
    ) {
        let v = LibraryVersion { major, minor, patch };
        let s = v.to_string();
        prop_assert_eq!(LibraryVersion::parse(&s), Ok(v));

        let bad = format!("{major}.{minor}.{bad_suffix}");
        prop_assert!(LibraryVersion::parse(&bad).is_err());
        let short = format!("{major}.{minor}");
        prop_assert_eq!(
            LibraryVersion::parse(&short),
            Ok(LibraryVersion { major, minor, patch: 0 })
        );
    }

    #[test]
    fn library_attach_enforces_auth_no_widening_and_tick_state_isolation(
        entity_id in "[a-z0-9_-]{1,16}",
        lib_id in "[a-f0-9]{8,16}",
        payload in prop::collection::vec(any::<u8>(), 0..32),
        major in 1u64..10,
    ) {
        let mut ceiling = BTreeSet::new();
        ceiling.insert("kv.get".to_owned());
        ceiling.insert("kv.set".to_owned());

        let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
        let mut held = BTreeSet::new();
        held.insert("kv.get".to_owned());

        let offer_ok = LibraryOffer {
            library_id: lib_id.clone(),
            version: LibraryVersion { major, minor: 0, patch: 0 },
            requirements: held.clone(),
            declares_migration: false,
        };

        // Unknown entity fails closed.
        prop_assert!(matches!(
            reg.attach("owner", &entity_id, offer_ok.clone()),
            Err(AttachRefusal::UnknownEntity)
        ));

        reg.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "widget".to_owned(),
            owner: "owner".to_owned(),
            held_caps: held,
        });

        // Unauthorized actor fails closed.
        prop_assert!(matches!(
            reg.attach("stranger", &entity_id, offer_ok.clone()),
            Err(AttachRefusal::NotAuthorized { .. })
        ), "expected AttachRefusal");

        // Widening beyond held_caps fails exhaustively.
        let mut widened = BTreeSet::new();
        widened.insert("kv.get".to_owned());
        widened.insert("kv.set".to_owned());
        let offer_wide = LibraryOffer {
            library_id: lib_id.clone(),
            version: LibraryVersion { major, minor: 0, patch: 0 },
            requirements: widened,
            declares_migration: false,
        };
        match reg.attach("owner", &entity_id, offer_wide) {
            Err(AttachRefusal::CapabilityWidening { widening }) => {
                prop_assert!(widening.contains("kv.set"));
                prop_assert!(!widening.contains("kv.get"));
            }
            other => prop_assert!(false, "expected CapabilityWidening, got {other:?}"),
        }

        // State write before attachment is active fails with NotAttached.
        prop_assert_eq!(
            reg.put_state(&entity_id, &lib_id, payload.clone()),
            Err(StateWriteRefusal::NotAttached)
        );

        // Authorized valid attach stages until begin_tick, then permits put/get_state.
        prop_assert!(reg.attach("owner", &entity_id, offer_ok).is_ok());
        prop_assert!(reg.attachment(&entity_id, &lib_id).is_none());
        let snap = reg.begin_tick();
        prop_assert!(snap.is_attached(&entity_id, &lib_id));
        prop_assert!(reg.put_state(&entity_id, &lib_id, payload.clone()).is_ok());
        prop_assert_eq!(reg.get_state(&entity_id, &lib_id), Some(payload.as_slice()));
    }

    #[test]
    fn role_config_validation_versioning_and_grant_lifecycle(
        world in "[a-z0-9_-]{1,16}",
        role_name in "[a-z][a-z0-9_-]{0,15}",
        agent_bytes in any::<[u8; 32]>(),
        now in 1u64..1_000_000,
    ) {
        for starter in starter_roles() {
            prop_assert!(starter.validate().is_ok());
            prop_assert!(starter.lifetime_within_bounds(starter.lifetime_min_secs));
            prop_assert!(starter.lifetime_within_bounds(starter.lifetime_max_secs));
        }

        let valid_def = RoleDefinition {
            name: role_name.clone(),
            ceiling: WorldScopes::JOIN,
            lifetime_min_secs: MIN_LIFETIME_SECS,
            lifetime_max_secs: MAX_LIFETIME_SECS,
            quota_class: QuotaClass {
                budget: Quota {
                    frames: 10,
                    tool_calls: 10,
                    program_invocations: 10,
                },
                replenishment: Some(Replenishment {
                    every_secs: 60,
                    amount: Quota {
                        frames: 1,
                        tool_calls: 1,
                        program_invocations: 1,
                    },
                }),
            },
            review: ReviewPolicy {
                queue_above_ceiling: false,
                digest_every_refusals: 0,
            },
            powers: WorldPowers::EMPTY,
        };
        prop_assert!(valid_def.validate().is_ok());

        // Zero replenishment cadence is rejected.
        let mut bad_rep = valid_def.clone();
        bad_rep.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota {
                frames: 1,
                tool_calls: 1,
                program_invocations: 1,
            },
        });
        prop_assert_eq!(bad_rep.validate(), Err(RoleConfigError::BadReplenishment));

        // Inverted lifetime bounds are rejected.
        let mut bad_life = valid_def.clone();
        bad_life.lifetime_min_secs = MAX_LIFETIME_SECS;
        bad_life.lifetime_max_secs = MIN_LIFETIME_SECS;
        prop_assert_eq!(bad_life.validate(), Err(RoleConfigError::BadLifetimeBounds));

        // Upsert creates at version 1, edits increment to version 2.
        let mut reg = RoleRegistry::new(world);
        let c = reg.upsert(valid_def.clone(), "owner", now);
        prop_assert!(c.decision.is_ok());
        prop_assert_eq!(c.event.kind, EVENT_ROLE_CREATE);
        prop_assert_eq!(reg.record(&role_name).map(|r| r.version), Some(1));

        let e = reg.upsert(valid_def, "owner", now + 1);
        prop_assert!(e.decision.is_ok());
        prop_assert_eq!(e.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(reg.record(&role_name).map(|r| r.version), Some(2));

        // Grant -> duplicate grant refused -> revoke -> duplicate revoke refused.
        let agent = AgentId(agent_bytes);
        prop_assert!(reg.grant(&role_name, agent, "owner", now + 2).decision.is_ok());
        prop_assert_eq!(
            reg.grant(&role_name, agent, "owner", now + 3).decision,
            Err(RoleConfigError::AlreadyGranted)
        );
        prop_assert!(reg.revoke(&role_name, agent, "owner", now + 4).decision.is_ok());
        prop_assert_eq!(
            reg.revoke(&role_name, agent, "owner", now + 5).decision,
            Err(RoleConfigError::UnknownGrant)
        );
    }

    #[test]
    fn library_gate_propagates_resolution_refusal_and_fails_closed_when_uncertified(
        world in "[a-z0-9_-]{1,16}",
        lib in "[a-z0-9_-]{1,16}",
        hash in "[a-f0-9]{16}",
    ) {
        let mut subreasons = BTreeSet::new();
        for sr in [
            GateSubreason::NotOnPlatform,
            GateSubreason::NotRequested,
            GateSubreason::UnknownRequirement,
            GateSubreason::VersionMismatch,
            GateSubreason::DeclarationMismatch,
            GateSubreason::UncertifiedUsedSet,
            GateSubreason::UnverifiedProvenance,
        ] {
            prop_assert!(subreasons.insert(sr.as_str()));
        }
        prop_assert_eq!(subreasons.len(), 7);

        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: false,
            require_checked: false,
        };

        // Resolution refusal is propagated unchanged with diagnostic: None.
        let refused_rec = ResolutionRecord {
            importing_world: world.clone(),
            library_name: lib.clone(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: hash.clone(),
            source: ImportSource::Registry,
            declared_only: false,
            closure: Vec::new(),
            transitive_requirements: Vec::new(),
            checked_surface: None,
            outcome: ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
                hash: hash.clone(),
            }),
        };
        let v_ref = check_import(&refused_rec, &PROVIDER_REGISTRY, &inputs);
        prop_assert!(matches!(v_ref.outcome, GateOutcome::ResolutionRefused(_)));
        prop_assert!(v_ref.diagnostic.is_none());

        // Resolved record with uncertified used set fails closed with UncertifiedUsedSet.
        let ok_rec = ResolutionRecord {
            importing_world: world,
            library_name: lib,
            library_version: "1.0.0".to_owned(),
            manifest_hash: hash,
            source: ImportSource::Registry,
            declared_only: false,
            closure: Vec::new(),
            transitive_requirements: Vec::new(),
            checked_surface: None,
            outcome: ResolutionOutcome::Resolved,
        };
        let v_uncert = check_import(&ok_rec, &PROVIDER_REGISTRY, &inputs);
        match (&v_uncert.outcome, &v_uncert.diagnostic) {
            (GateOutcome::Refused(failures), Some(diag)) => {
                prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
                prop_assert!(failures
                    .iter()
                    .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
            }
            other => prop_assert!(false, "expected Refused + diagnostic, got {other:?}"),
        }
    }
}
