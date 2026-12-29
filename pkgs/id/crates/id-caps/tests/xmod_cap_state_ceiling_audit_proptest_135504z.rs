//! Cross-module property-based tests for `cap_state` and `ceiling_audit`.
//!
//! Producer run: 2026-12-26T13:55:04Z (2026-12-26T07:55:04-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T13:55:04Z|2026-12-26T07:55:04-06:00
//! Refs #4403, Refs #25105

use std::collections::BTreeMap;

use id_caps::cap_expr::{ParamVal, ShortfallReason};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional,
};
use id_caps::ceiling_audit::{
    audit_declared_purity, audit_default_registry, audit_default_registry_with_purity_ceiling,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    // Old level names (Pure/ReadScoped/WriteScoped) map onto the
    // current lattice, keeping a monotone spread.
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_shortfall_reason() -> impl Strategy<Value = ShortfallReason> {
    // Renamed variants: NotInCeiling -> NotOfferedByHost,
    // ParamDisallowed -> UnknownParameter, MissingProvider ->
    // UnknownCapability.
    prop_oneof![
        Just(ShortfallReason::NotOfferedByHost),
        Just(ShortfallReason::UnknownParameter),
        Just(ShortfallReason::UnknownCapability),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        any::<bool>().prop_map(ParamVal::Bool),
        any::<i64>().prop_map(ParamVal::Int),
        "[a-z0-9._-]{1,16}".prop_map(ParamVal::Str),
    ]
}

fn arb_cap_state_optional() -> impl Strategy<Value = CapStateOptional> {
    (
        any::<bool>(),
        proptest::option::of(arb_shortfall_reason()),
        proptest::option::of("[a-z0-9 _-]{1,24}"),
    )
        .prop_map(|(granted, reason, degrade_note)| CapStateOptional {
            granted,
            reason: if granted { None } else { reason },
            // A granted optional clause carries neither a reason nor a
            // degrade note (enforced by CapStateEvent::from_json).
            degrade_note: if granted { None } else { degrade_note },
        })
}

fn arb_cap_state_event() -> impl Strategy<Value = CapStateEvent> {
    (
        "[0-9a-f]{16,64}",
        prop::collection::btree_map(
            "[a-z][a-z0-9_.]{1,15}",
            prop::collection::btree_map("[a-z][a-z0-9_]{0,11}", arb_param_val(), 0..4),
            0..5,
        ),
        prop::collection::btree_map("[a-z][a-z0-9_]{1,15}", arb_cap_state_optional(), 0..5),
    )
        .prop_map(|(agreement_hash, granted, optional)| CapStateEvent {
            agreement_hash,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        })
}

proptest! {
    #[test]
    fn cap_state_json_roundtrip_and_query_invariants(event in arb_cap_state_event()) {
        let json_res = event.to_json();
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let decoded_res = CapStateEvent::from_json(&json);
            prop_assert!(decoded_res.is_ok());
            if let Ok(decoded) = decoded_res {
                prop_assert_eq!(&decoded, &event);
                prop_assert_eq!(decoded.granted_count(), event.granted.len());
                prop_assert_eq!(decoded.optional_count(), event.optional.len());
                for (cap, params) in &event.granted {
                    prop_assert!(decoded.cap_granted(cap));
                    prop_assert_eq!(decoded.granted_params(cap), Some(params));
                }
                for (id, opt) in &event.optional {
                    prop_assert_eq!(decoded.optional_granted(id), opt.granted);
                    prop_assert_eq!(decoded.optional_reason(id), opt.reason);
                    prop_assert_eq!(decoded.optional_degrade_note(id), opt.degrade_note.as_deref());
                }
            }
        }
    }

    #[test]
    fn cap_state_rejects_wrong_kind_or_unsupported_version(
        mut event in arb_cap_state_event(),
        bad_kind in "[a-z_]{1,12}".prop_filter("must differ from CAP_STATE_KIND", |s| s != CAP_STATE_KIND),
        bad_version in any::<u32>().prop_filter("must differ from CAP_STATE_VERSION", |&v| v != CAP_STATE_VERSION),
    ) {
        let mut wrong_kind = event.clone();
        wrong_kind.kind = bad_kind;
        if let Ok(json) = wrong_kind.to_json() {
            let err = CapStateEvent::from_json(&json);
            prop_assert!(matches!(err, Err(CapStateError::WrongKind { .. })), "expected WrongKind");
        }

        event.version = bad_version;
        if let Ok(json) = event.to_json() {
            let err = CapStateEvent::from_json(&json);
            prop_assert!(matches!(err, Err(CapStateError::UnsupportedVersion { .. })), "expected UnsupportedVersion");
        }
    }

    #[test]
    fn ceiling_audit_purity_ceiling_monotone_and_fail_closed_unknowns(
        level_a in arb_purity_level(),
        level_b in arb_purity_level(),
        declared in arb_purity_level(),
    ) {
        let base_audit = audit_default_registry();
        let (low, high) = if level_a <= level_b {
            (level_a, level_b)
        } else {
            (level_b, level_a)
        };
        let audit_low = audit_default_registry_with_purity_ceiling(low);
        let audit_high = audit_default_registry_with_purity_ceiling(high);

        // Stricter (lower) purity ceiling produces at least as many purity findings.
        prop_assert!(audit_low.purity_findings().count() >= audit_high.purity_findings().count());
        prop_assert_eq!(
            audit_low.in_default_ceiling().count(),
            base_audit.in_default_ceiling().count()
        );
        prop_assert_eq!(
            audit_low.effective_default_purity_level(),
            base_audit.effective_default_purity_level()
        );

        // Unregistered/wildcard names must always fail closed under declared purity audit.
        let unknown_findings = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[("*", declared), ("<unknown>", declared), ("RegistryProbe", declared)],
        );
        prop_assert_eq!(unknown_findings.len(), 3);
        for finding in &unknown_findings {
            prop_assert!(finding.is_purity_finding());
        }
    }

    #[test]
    fn cap_state_granted_entries_match_default_registry_audit_entries(
        agreement_hash in "[0-9a-f]{32}",
    ) {
        let audit = audit_default_registry();
        let mut granted = BTreeMap::new();
        for entry in audit.in_default_ceiling() {
            granted.insert(entry.name.to_owned(), BTreeMap::new());
        }
        let event = CapStateEvent {
            agreement_hash,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        prop_assert_eq!(event.granted_count(), audit.in_default_ceiling().count());
        for entry in audit.in_default_ceiling() {
            prop_assert!(event.cap_granted(entry.name));
        }
    }
}
