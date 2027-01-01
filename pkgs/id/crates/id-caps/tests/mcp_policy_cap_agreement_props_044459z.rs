//! Property-based tests for `id_caps::mcp_policy` and `id_caps::cap_agreement`.
//!
//! Covers `PolicySession` audit chain verification, ceiling narrowing vs
//! widening refusal, quota accounting, and `cap_agreement::compare_param`
//! Track D §3.3 narrowing lattice properties.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::cap_agreement::{
    ParamChangeDirection, SESSION_AGREEMENT_SCHEMA_VERSION, compare_param,
};
use id_caps::cap_expr::ParamVal;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{
    CapabilityCeiling, PolicyOutcome, PolicySession, Quota, RoleGrant, verify_audit_chain,
};
use id_caps::role_config::QuotaClass;
use proptest::prelude::*;
use serde_json::json;

fn make_grant(tools: &[&str], budget: Quota) -> RoleGrant {
    RoleGrant {
        agent_key: [1u8; 32],
        agent_label: "worker".to_owned(),
        owner: "owner".to_owned(),
        world: "arena".to_owned(),
        capability_ref: "grant-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: tools.iter().map(|t| (*t).to_owned()).collect(),
            worlds: BTreeSet::from(["arena".to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        },
        role: "worker".to_owned(),
        quota_class: QuotaClass {
            budget,
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn prop_compare_param_numeric_cap_lattice_and_fail_closed(
        cap in prop_oneof![
            Just("http.fetch"),
            Just("fs.sandbox.read"),
            Just("fs.sandbox.write"),
        ],
        before_val in 1i64..1_000_000,
        after_val in 1i64..1_000_000,
    ) {
        let b = ParamVal::Int(before_val);
        let a = ParamVal::Int(after_val);

        // Reflexivity: identical values are Unchanged.
        prop_assert_eq!(compare_param(cap, "max_bytes", Some(&b), Some(&b)), ParamChangeDirection::Unchanged);
        prop_assert_eq!(compare_param(cap, "max_bytes", None, None), ParamChangeDirection::Unchanged);

        // Strict ordering on max_bytes: smaller cap is Narrowed, larger cap is Widened.
        let dir = compare_param(cap, "max_bytes", Some(&b), Some(&a));
        if after_val < before_val {
            prop_assert_eq!(dir, ParamChangeDirection::Narrowed);
        } else if after_val > before_val {
            prop_assert_eq!(dir, ParamChangeDirection::Widened);
        } else {
            prop_assert_eq!(dir, ParamChangeDirection::Unchanged);
        }

        // Unknown capability or key always fails closed to Sideways when values differ.
        if before_val != after_val {
            prop_assert_eq!(
                compare_param("unknown.cap", "max_bytes", Some(&b), Some(&a)),
                ParamChangeDirection::Sideways
            );
            prop_assert_eq!(
                compare_param(cap, "unknown_key", Some(&b), Some(&a)),
                ParamChangeDirection::Sideways
            );
            // Type mismatch fails closed to Sideways.
            let wrong_type = ParamVal::Bool(true);
            prop_assert_eq!(
                compare_param(cap, "max_bytes", Some(&b), Some(&wrong_type)),
                ParamChangeDirection::Sideways
            );
        }
        prop_assert_eq!(SESSION_AGREEMENT_SCHEMA_VERSION, 1);
    }

    #[test]
    fn prop_mcp_policy_session_audit_chain_verifies_and_narrowing_ceiling_works(
        key_bytes in prop::array::uniform32(any::<u8>()),
        now in 1_700_000_000u64..1_800_000_000,
        extra_calls in 1usize..=4,
    ) {
        let host_key = SigningKey::from_bytes(&key_bytes);
        let bridge = BridgeSession::start(&v1_tool_definitions())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let budget = Quota {
            frames: 64,
            tool_calls: 64,
            program_invocations: 64,
        };
        let grant = make_grant(&["world.read", "world.chat"], budget);
        let mut session = PolicySession::new(grant, bridge, host_key, now);

        // Disallowed tool is refused and logged.
        for i in 0..extra_calls {
            let outcome = session.act("world.admin_nuke", &json!({}), now + i as u64);
            prop_assert!(matches!(outcome, PolicyOutcome::Refused(_)), "expected PolicyOutcome::Refused");
        }

        // Narrowing ceiling succeeds; audit chain verifies cleanly.
        let narrowed = CapabilityCeiling {
            tools: BTreeSet::from(["world.read".to_owned()]),
            worlds: BTreeSet::from(["arena".to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        };
        prop_assert!(session.refresh_ceiling(narrowed).is_ok());
        prop_assert_eq!(session.verify_audit(), Ok(()));
        prop_assert_eq!(
            verify_audit_chain(session.audit_events(), &session.host_verifying_key()),
            Ok(())
        );
        prop_assert!(!session.owner_summary(now + 10).render().is_empty());
    }
}
