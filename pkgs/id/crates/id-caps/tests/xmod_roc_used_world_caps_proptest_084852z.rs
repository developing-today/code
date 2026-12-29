//! Cross-module property-based tests for `roc_cap_req`, `used_caps`, and
//! `world_caps` (`20261224-084852z`).
//!
//! Verifies:
//! - `compose_capability_declarations` pure-platform omission (`Ok(None)` for
//!   empty `AllOf([])` at `PurityLevel::L1Pure`) vs. refusal for non-pure
//!   levels with empty request surface.
//! - `CapLedger::decide_for` grant-on-use, ceiling (`set_allowed`), and
//!   actor-denial precedence invariants.
//! - `Subscription::parse` / `spec()` round-trip and `LocationSource::parse` /
//!   `as_str()` bijection.

use std::collections::BTreeSet;

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc};
use id_caps::roc_cap_req::compose_capability_declarations;
use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationSource, PROVIDER_REGISTRY, PurityLevel, Subscription,
    is_known, is_sensor_cap, validate_kv_key,
};
use proptest::prelude::*;

fn arb_location_source() -> impl Strategy<Value = LocationSource> {
    prop_oneof![
        Just(LocationSource::Gnss),
        Just(LocationSource::Network),
        Just(LocationSource::Ip),
        Just(LocationSource::CallerSupplied),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cap_ledger_respects_ceiling_grant_and_actor_permission(
        cap_idx in 0usize..128usize,
        in_granted in any::<bool>(),
        in_allowed in any::<bool>(),
        grant_on_use in any::<bool>(),
        actor_permits in any::<bool>(),
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assert!(!entries.is_empty());
        let cap = entries[cap_idx % entries.len()].name;
        prop_assert!(is_known(cap));

        let mut granted = BTreeSet::new();
        if in_granted {
            granted.insert(cap.to_owned());
        }
        let mut allowed = BTreeSet::new();
        if in_allowed {
            allowed.insert(cap.to_owned());
        }

        let mut ledger = CapLedger::new(granted, grant_on_use);
        ledger.set_allowed(allowed);
        let decision = ledger.decide_for(cap, actor_permits);

        if !in_allowed {
            prop_assert_eq!(decision, Decision::Deny(CapError::outside_ceiling()));
        } else if !actor_permits {
            prop_assert_eq!(decision, Decision::Deny(CapError::actor_denied()));
        } else if in_granted {
            prop_assert_eq!(decision, Decision::Allow);
            prop_assert!(ledger.is_granted(cap));
        } else if is_sensor_cap(cap) {
            prop_assert_eq!(decision, Decision::Deny(CapError::consent_required()));
        } else if grant_on_use {
            prop_assert_eq!(decision, Decision::AllowAndGrant);
            prop_assert!(ledger.is_granted(cap));
        } else {
            prop_assert_eq!(decision, Decision::Deny(CapError::denied()));
        }
    }

    #[test]
    fn prop_location_source_roundtrip_and_kv_key_validation(
        source in arb_location_source(),
        key in "[a-zA-Z0-9._/-]{1,64}",
    ) {
        prop_assert_eq!(LocationSource::parse(source.as_str()), Some(source));
        prop_assert!(validate_kv_key(&key).is_ok());

        let sub = Subscription::parse("players");
        prop_assert_eq!(sub.cap(), "players");
        prop_assert_eq!(sub.spec(), "players");
    }
}

#[test]
fn compose_capability_declarations_omits_pure_empty_surface_and_rejects_impure_empty() {
    let empty_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: Vec::new(),
    };
    let pure_res = compose_capability_declarations(&empty_doc, PurityLevel::L1Pure);
    assert!(matches!(pure_res, Ok(None)));

    let impure_res = compose_capability_declarations(&empty_doc, PurityLevel::L4GraphContained);
    assert!(impure_res.is_err());
}
