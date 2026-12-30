//! Defensive offline-replay verification tests for `id_caps::role_config`.
//!
//! Covers starter-role installation and versioning, `upsert` create/edit
//! version monotonicity and non-mutating refusal auditing, `grant` and `revoke`
//! refusal semantics (`UnknownRole`, `AlreadyGranted`, `UnknownGrant`),
//! `RoleDefinition::validate` boundary checks, `#[serde(deny_unknown_fields)]`
//! replay tamper rejection, and deterministic lexicographic enumeration.
//!
//! Refs #8299.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn agent(seed: u8) -> AgentId {
    AgentId([seed; 32])
}

fn valid_role(name: &str) -> RoleDefinition {
    RoleDefinition {
        name: name.to_owned(),
        ceiling: WorldScopes::JOIN.union(WorldScopes::HISTORY),
        lifetime_min_secs: MIN_LIFETIME_SECS,
        lifetime_max_secs: 3_600,
        quota_class: QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: 100,
                program_invocations: 10,
            },
            replenishment: Some(Replenishment {
                every_secs: 600,
                amount: Quota {
                    frames: 50,
                    tool_calls: 50,
                    program_invocations: 5,
                },
            }),
        },
        review: ReviewPolicy {
            queue_above_ceiling: true,
            digest_every_refusals: 5,
        },
        powers: WorldPowers::EMPTY,
    }
}

#[test]
fn starter_roles_install_at_version_one_and_audit_every_create() {
    assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
    let starters = starter_roles();
    assert!(!starters.is_empty());

    let mut reg = RoleRegistry::new("world-alpha");
    assert_eq!(reg.world(), "world-alpha");

    let outcomes = reg.install_starters("owner-1", 1_000);
    assert_eq!(outcomes.len(), starters.len());
    for outcome in &outcomes {
        assert_eq!(outcome.decision, Ok(()));
        assert_eq!(outcome.event.kind, EVENT_ROLE_CREATE);
        assert_eq!(outcome.event.outcome, "executed");
    }
    for def in &starters {
        let rec = reg.record(&def.name).expect("starter installed");
        assert_eq!(rec.version, 1);
    }
    assert_eq!(reg.events().len(), starters.len());
}

#[test]
fn upsert_bumps_version_on_edit_and_audits_invalid_definitions_without_mutating() {
    let mut reg = RoleRegistry::new("world-beta");
    let first = reg.upsert(valid_role("scout"), "owner-1", 100);
    assert_eq!(first.decision, Ok(()));
    assert_eq!(first.event.kind, EVENT_ROLE_CREATE);
    assert_eq!(reg.record("scout").expect("scout").version, 1);

    // Valid edit bumps version from 1 to 2 and records EVENT_ROLE_EDIT.
    let mut edited = valid_role("scout");
    edited.lifetime_max_secs = 7_200;
    let second = reg.upsert(edited, "owner-1", 200);
    assert_eq!(second.decision, Ok(()));
    assert_eq!(second.event.kind, EVENT_ROLE_EDIT);
    assert_eq!(reg.record("scout").expect("scout").version, 2);
    assert_eq!(
        reg.record("scout")
            .expect("scout")
            .definition
            .lifetime_max_secs,
        7_200
    );

    // Invalid edit leaves version 2 intact while still appending a refused audit event.
    let mut invalid = valid_role("scout");
    invalid.lifetime_min_secs = 5_000;
    invalid.lifetime_max_secs = 4_000;
    let third = reg.upsert(invalid, "owner-1", 300);
    assert_eq!(third.decision, Err(RoleConfigError::BadLifetimeBounds));
    assert_eq!(third.event.kind, EVENT_ROLE_EDIT);
    assert_eq!(third.event.outcome, "refused:bad_lifetime_bounds");
    assert_eq!(reg.record("scout").expect("scout").version, 2);
    assert_eq!(reg.events().len(), 3);
}

#[test]
fn grant_and_revoke_enforce_unknown_role_duplicate_grant_and_unknown_grant_refusals() {
    let mut reg = RoleRegistry::new("world-gamma");
    let a1 = agent(1);

    // Granting an unknown role fails closed and audits the refusal.
    let unk_role = reg.grant("nonexistent", a1, "owner-1", 10);
    assert_eq!(unk_role.decision, Err(RoleConfigError::UnknownRole));
    assert_eq!(unk_role.event.kind, EVENT_ROLE_GRANT);
    assert_eq!(unk_role.event.outcome, "refused:unknown_role");

    reg.upsert(valid_role("observer"), "owner-1", 20);
    let granted = reg.grant("observer", a1, "owner-1", 30);
    assert_eq!(granted.decision, Ok(()));
    assert_eq!(reg.list_grants().len(), 1);

    // Duplicate grant for the same (role, agent) is refused.
    let dup = reg.grant("observer", a1, "owner-1", 40);
    assert_eq!(dup.decision, Err(RoleConfigError::AlreadyGranted));
    assert_eq!(dup.event.outcome, "refused:already_granted");

    // Revoking removes the grant; revoking a second time fails with UnknownGrant.
    let rev1 = reg.revoke("observer", a1, "owner-1", 50);
    assert_eq!(rev1.decision, Ok(()));
    assert_eq!(rev1.event.kind, EVENT_ROLE_REVOKE);
    assert!(reg.list_grants().is_empty());

    let rev2 = reg.revoke("observer", a1, "owner-1", 60);
    assert_eq!(rev2.decision, Err(RoleConfigError::UnknownGrant));
    assert_eq!(rev2.event.outcome, "refused:unknown_grant");
}

#[test]
fn role_definition_validate_rejects_bad_name_lifetime_bounds_and_zero_replenishment() {
    assert_eq!(valid_role("").validate(), Err(RoleConfigError::BadName));
    assert_eq!(
        valid_role(&"x".repeat(MAX_NAME_BYTES + 1)).validate(),
        Err(RoleConfigError::BadName)
    );

    let mut below_min = valid_role("r1");
    below_min.lifetime_min_secs = MIN_LIFETIME_SECS.saturating_sub(1);
    if MIN_LIFETIME_SECS > 0 {
        assert_eq!(
            below_min.validate(),
            Err(RoleConfigError::BadLifetimeBounds)
        );
    }

    let mut above_max = valid_role("r2");
    above_max.lifetime_max_secs = MAX_LIFETIME_SECS.saturating_add(1);
    assert_eq!(
        above_max.validate(),
        Err(RoleConfigError::BadLifetimeBounds)
    );

    let mut zero_cadence = valid_role("r3");
    zero_cadence.quota_class.replenishment = Some(Replenishment {
        every_secs: 0,
        amount: Quota::default(),
    });
    assert_eq!(
        zero_cadence.validate(),
        Err(RoleConfigError::BadReplenishment)
    );

    let role = valid_role("r4");
    assert!(role.lifetime_within_bounds(MIN_LIFETIME_SECS));
    assert!(role.lifetime_within_bounds(3_600));
    assert!(!role.lifetime_within_bounds(3_601));
}

#[test]
fn role_definition_serde_roundtrip_rejects_unknown_fields() {
    let role = valid_role("auditor");
    let json = serde_json::to_string(&role).expect("serialize role");
    let decoded: RoleDefinition = serde_json::from_str(&json).expect("deserialize role");
    assert_eq!(decoded, role);

    // Injecting an unknown field must fail deserialization (`deny_unknown_fields`).
    let mut val: serde_json::Value = serde_json::from_str(&json).expect("parse json");
    val.as_object_mut().expect("json object").insert(
        "injected_privilege".to_owned(),
        serde_json::Value::Bool(true),
    );
    assert!(serde_json::from_value::<RoleDefinition>(val).is_err());
}

#[test]
fn list_grants_and_records_preserve_deterministic_lexicographic_order() {
    let mut reg = RoleRegistry::new("world-order");
    reg.upsert(valid_role("zeta"), "owner", 1);
    reg.upsert(valid_role("alpha"), "owner", 2);
    reg.grant("zeta", agent(2), "owner", 3);
    reg.grant("alpha", agent(9), "owner", 4);
    reg.grant("alpha", agent(1), "owner", 5);

    let rec_names: Vec<&str> = reg
        .records()
        .iter()
        .map(|r| r.definition.name.as_str())
        .collect();
    assert_eq!(rec_names, vec!["alpha", "zeta"]);

    let grant_pairs: Vec<(&str, AgentId)> = reg
        .list_grants()
        .iter()
        .map(|g| (g.role.as_str(), g.agent))
        .collect();
    assert_eq!(
        grant_pairs,
        vec![("alpha", agent(1)), ("alpha", agent(9)), ("zeta", agent(2))]
    );
}
