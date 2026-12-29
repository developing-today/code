//! Contract tests pinning `id_caps::role_config` against `WANTS_PROTOCOL.md`
//! drift (#20792, #20785, #28216, #8299, #6301).
//!
//! `pkgs/id/crates/id-caps/src/role_config.rs` implements versioned world role
//! definitions, starter roles, explicit owner-enumerable grants/revocations,
//! and lossless audit events (including refusals). `WANTS_PROTOCOL.md`
//! currently contains zero references to this module; this standalone,
//! file-disjoint integration suite pins its public contract.

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    ROLE_CONFIG_SCHEMA_VERSION, Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition,
    RoleRegistry, starter_roles,
};
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use serde_json::json;

const NOW: u64 = 1_750_000_000;
const OWNER: &str = "owner-key-hex";

fn make_agent(seed: u8) -> AgentId {
    AgentId([seed; 32])
}

fn valid_definition(name: &str) -> RoleDefinition {
    RoleDefinition {
        name: name.to_owned(),
        ceiling: WorldScopes::JOIN.union(WorldScopes::HISTORY),
        lifetime_min_secs: MIN_LIFETIME_SECS,
        lifetime_max_secs: MAX_LIFETIME_SECS,
        quota_class: QuotaClass {
            budget: Quota {
                frames: 1_000,
                tool_calls: 500,
                program_invocations: 50,
            },
            replenishment: Some(Replenishment {
                every_secs: 600,
                amount: Quota {
                    frames: 100,
                    tool_calls: 50,
                    program_invocations: 5,
                },
            }),
        },
        review: ReviewPolicy {
            queue_above_ceiling: true,
            digest_every_refusals: 4,
        },
        powers: WorldPowers::EMPTY,
    }
}

#[test]
fn schema_constants_event_kinds_and_error_codes_are_canonical() {
    assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(EVENT_ROLE_CREATE, "role.create");
    assert_eq!(EVENT_ROLE_EDIT, "role.edit");
    assert_eq!(EVENT_ROLE_GRANT, "role.grant");
    assert_eq!(EVENT_ROLE_REVOKE, "role.revoke");

    let expected_codes = [
        (RoleConfigError::BadName, "bad_name"),
        (RoleConfigError::BadCeilingBits, "bad_ceiling_bits"),
        (RoleConfigError::BadPowerBits, "bad_power_bits"),
        (RoleConfigError::BadLifetimeBounds, "bad_lifetime_bounds"),
        (RoleConfigError::BadReplenishment, "bad_replenishment"),
        (RoleConfigError::UnknownRole, "unknown_role"),
        (RoleConfigError::UnknownGrant, "unknown_grant"),
        (RoleConfigError::AlreadyGranted, "already_granted"),
    ];
    for (err, code) in expected_codes {
        assert_eq!(err.code(), code);
    }
}

#[test]
fn role_definition_validation_and_lifetime_bounds_are_fail_closed() -> Result<(), String> {
    let base = valid_definition("moderator");
    assert_eq!(base.validate(), Ok(()));
    assert!(base.lifetime_within_bounds(MIN_LIFETIME_SECS));
    assert!(base.lifetime_within_bounds(MAX_LIFETIME_SECS));
    assert!(!base.lifetime_within_bounds(MIN_LIFETIME_SECS.saturating_sub(1)));
    assert!(!base.lifetime_within_bounds(MAX_LIFETIME_SECS.saturating_add(1)));

    // Empty and over-length names are refused.
    let empty_name = RoleDefinition {
        name: String::new(),
        ..base.clone()
    };
    assert_eq!(empty_name.validate(), Err(RoleConfigError::BadName));

    let too_long = RoleDefinition {
        name: "a".repeat(MAX_NAME_BYTES + 1),
        ..base.clone()
    };
    assert_eq!(too_long.validate(), Err(RoleConfigError::BadName));

    // Out-of-range or inverted lifetime bounds are refused.
    let below_min = RoleDefinition {
        lifetime_min_secs: MIN_LIFETIME_SECS - 1,
        ..base.clone()
    };
    assert_eq!(
        below_min.validate(),
        Err(RoleConfigError::BadLifetimeBounds)
    );

    let above_max = RoleDefinition {
        lifetime_max_secs: MAX_LIFETIME_SECS + 1,
        ..base.clone()
    };
    assert_eq!(
        above_max.validate(),
        Err(RoleConfigError::BadLifetimeBounds)
    );

    let inverted = RoleDefinition {
        lifetime_min_secs: MIN_LIFETIME_SECS + 100,
        lifetime_max_secs: MIN_LIFETIME_SECS + 10,
        ..base.clone()
    };
    assert_eq!(inverted.validate(), Err(RoleConfigError::BadLifetimeBounds));

    // Zero replenishment cadence is refused.
    let zero_cadence = RoleDefinition {
        quota_class: QuotaClass {
            budget: Quota::default(),
            replenishment: Some(Replenishment {
                every_secs: 0,
                amount: Quota::default(),
            }),
        },
        ..base.clone()
    };
    assert_eq!(
        zero_cadence.validate(),
        Err(RoleConfigError::BadReplenishment)
    );

    // Unknown ceiling bits and unknown power bits fail validation via serde.
    // Current wire widths: `WorldScopes` is a `u8` newtype and `WorldPowers`
    // a `u16` newtype, so an out-of-width value (e.g. `u64::MAX`) now fails
    // at deserialize time instead of reaching `validate()`. The unknown-bit
    // cases must use in-width values: scope bit 7 (`0b1000_0000`, pinned as
    // unrecognized by world_scopes' own `from_bits` test) and power bit 9
    // (`WorldPowers::ALL_BITS == (1 << 9) - 1`).
    let mut bad_ceiling_json =
        serde_json::to_value(&base).map_err(|err| format!("serialize failed: {err}"))?;
    bad_ceiling_json["ceiling"] = json!(0b1000_0000);
    let bad_ceiling: RoleDefinition = serde_json::from_value(bad_ceiling_json)
        .map_err(|err| format!("deserialize bad_ceiling failed: {err}"))?;
    assert_eq!(bad_ceiling.validate(), Err(RoleConfigError::BadCeilingBits));

    let mut bad_powers_json =
        serde_json::to_value(&base).map_err(|err| format!("serialize failed: {err}"))?;
    bad_powers_json["powers"] = json!(1u64 << 9);
    let bad_powers: RoleDefinition = serde_json::from_value(bad_powers_json)
        .map_err(|err| format!("deserialize bad_powers failed: {err}"))?;
    assert_eq!(bad_powers.validate(), Err(RoleConfigError::BadPowerBits));
    Ok(())
}

#[test]
fn starter_roles_install_as_ordinary_versioned_definitions() -> Result<(), String> {
    let starters = starter_roles();
    let names: Vec<&str> = starters.iter().map(|def| def.name.as_str()).collect();
    assert_eq!(names, vec!["observer", "participant", "archivist-editor"]);
    for def in &starters {
        assert_eq!(def.validate(), Ok(()));
        assert_eq!(def.powers, WorldPowers::EMPTY);
    }

    let mut registry = RoleRegistry::new("world-alpha");
    assert_eq!(registry.world(), "world-alpha");
    let outcomes = registry.install_starters(OWNER, NOW);
    assert_eq!(outcomes.len(), 3);
    for outcome in &outcomes {
        assert_eq!(outcome.decision, Ok(()));
        assert_eq!(outcome.event.kind, EVENT_ROLE_CREATE);
        assert_eq!(outcome.event.outcome, "executed");
        assert_eq!(outcome.event.world, "world-alpha");
    }

    // `records()` is sorted by name.
    let record_names: Vec<&str> = registry
        .records()
        .iter()
        .map(|rec| rec.definition.name.as_str())
        .collect();
    assert_eq!(
        record_names,
        vec!["archivist-editor", "observer", "participant"]
    );
    assert!(registry.records().iter().all(|rec| rec.version == 1));

    // Editing a starter bumps its version to 2 and emits EVENT_ROLE_EDIT.
    let mut edited = registry
        .record("observer")
        .ok_or_else(|| "missing observer record".to_owned())?
        .definition
        .clone();
    edited.review.queue_above_ceiling = true;
    let edit_outcome = registry.upsert(edited, OWNER, NOW + 10);
    assert_eq!(edit_outcome.decision, Ok(()));
    assert_eq!(edit_outcome.event.kind, EVENT_ROLE_EDIT);
    assert_eq!(edit_outcome.event.outcome, "executed");
    let updated = registry
        .record("observer")
        .ok_or_else(|| "missing updated observer record".to_owned())?;
    assert_eq!(updated.version, 2);
    assert!(updated.definition.review.queue_above_ceiling);
    Ok(())
}

#[test]
fn grants_revocations_and_refusals_emit_lossless_ordered_audit_events() {
    let mut registry = RoleRegistry::new("world-beta");
    let created = registry.upsert(valid_definition("builder"), OWNER, NOW);
    assert_eq!(created.decision, Ok(()));

    // Refused upsert does not mutate state and still appends an audit event.
    let bad_edit = RoleDefinition {
        lifetime_min_secs: 0,
        ..valid_definition("builder")
    };
    let refused_edit = registry.upsert(bad_edit, OWNER, NOW + 1);
    assert_eq!(
        refused_edit.decision,
        Err(RoleConfigError::BadLifetimeBounds)
    );
    assert_eq!(refused_edit.event.kind, EVENT_ROLE_EDIT);
    assert_eq!(refused_edit.event.outcome, "refused:bad_lifetime_bounds");
    assert_eq!(registry.record("builder").map(|r| r.version), Some(1));

    // Grant unknown role -> UnknownRole.
    let a1 = make_agent(1);
    let a2 = make_agent(2);
    let unknown_grant = registry.grant("nonexistent", a1, OWNER, NOW + 2);
    assert_eq!(unknown_grant.decision, Err(RoleConfigError::UnknownRole));
    assert_eq!(unknown_grant.event.kind, EVENT_ROLE_GRANT);
    assert_eq!(unknown_grant.event.outcome, "refused:unknown_role");
    assert_eq!(
        unknown_grant.event.agent.as_deref(),
        Some(a1.to_hex().as_str())
    );

    // Valid grants and duplicate grant refusal.
    let g2 = registry.grant("builder", a2, OWNER, NOW + 3);
    assert_eq!(g2.decision, Ok(()));
    let g1 = registry.grant("builder", a1, OWNER, NOW + 4);
    assert_eq!(g1.decision, Ok(()));
    let dup = registry.grant("builder", a1, OWNER, NOW + 5);
    assert_eq!(dup.decision, Err(RoleConfigError::AlreadyGranted));
    assert_eq!(dup.event.outcome, "refused:already_granted");

    // `list_grants()` is ordered by (role, agent hex).
    let listed: Vec<AgentId> = registry.list_grants().iter().map(|g| g.agent).collect();
    assert_eq!(listed, vec![a1, a2]);

    // Revoke existing grant and then attempt duplicate revoke.
    let rev = registry.revoke("builder", a1, OWNER, NOW + 6);
    assert_eq!(rev.decision, Ok(()));
    assert_eq!(rev.event.kind, EVENT_ROLE_REVOKE);
    assert_eq!(rev.event.outcome, "executed");
    let rev_again = registry.revoke("builder", a1, OWNER, NOW + 7);
    assert_eq!(rev_again.decision, Err(RoleConfigError::UnknownGrant));
    assert_eq!(rev_again.event.outcome, "refused:unknown_grant");

    assert_eq!(registry.list_grants().len(), 1);
    assert_eq!(registry.list_grants()[0].agent, a2);
    assert_eq!(registry.events().len(), 8);
}

#[test]
fn role_definition_serde_denies_unknown_fields_and_omits_empty_powers() -> Result<(), String> {
    let def = valid_definition("steward");
    let val = serde_json::to_value(&def).map_err(|err| format!("serialize failed: {err}"))?;
    assert!(
        val.get("powers").is_none(),
        "empty powers must be omitted on serialize"
    );

    let roundtrip: RoleDefinition =
        serde_json::from_value(val.clone()).map_err(|err| format!("roundtrip failed: {err}"))?;
    assert_eq!(roundtrip, def);

    // Unknown top-level field must fail closed (`deny_unknown_fields`).
    let mut with_extra = val;
    if let Some(obj) = with_extra.as_object_mut() {
        obj.insert("unexpected_field".to_owned(), json!(true));
    }
    assert!(serde_json::from_value::<RoleDefinition>(with_extra).is_err());

    // Non-empty powers serialize and round-trip losslessly.
    let powered = RoleDefinition {
        powers: WorldPowers::MUTE.union(WorldPowers::SEE_LOCKS),
        ..def
    };
    let powered_val =
        serde_json::to_value(&powered).map_err(|err| format!("serialize powered failed: {err}"))?;
    assert!(powered_val.get("powers").is_some());
    let powered_back: RoleDefinition = serde_json::from_value(powered_val)
        .map_err(|err| format!("deserialize powered failed: {err}"))?;
    assert_eq!(powered_back, powered);
    Ok(())
}
