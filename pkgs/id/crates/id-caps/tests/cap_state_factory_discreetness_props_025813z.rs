//! Property-based tests for `cap_state` and `factory_discreetness` (`id-caps`).
//!
//! Covers `CapStateEvent` construction from `EvalOutcome`, JSON round-trip and
//! fail-closed validation, `first_reason` shortfall traversal, uncertified-scan
//! refusal in `verify_factory_discreetness`, and read-only `sense_key_projection`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    EvalOutcome, NarrowedCapGrant, OptionalResolution, ParamVal, ShortfallNode, ShortfallReason,
};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional, first_reason,
};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, SenseKeyProjection, SenseKeyRefusal, sense_key_projection,
    verify_factory_discreetness,
};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PurityLevel, default_ceiling_names};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = ShortfallReason> {
    prop_oneof![
        Just(ShortfallReason::UnknownCapability),
        Just(ShortfallReason::NotOfferedByHost),
        Just(ShortfallReason::NotOfferedByClient),
        Just(ShortfallReason::DeniedByUser),
        Just(ShortfallReason::UnknownParameter),
        Just(ShortfallReason::InvalidParameterType),
        Just(ShortfallReason::ParamNarrowingViolation),
        Just(ShortfallReason::IncompatibleMerge),
        Just(ShortfallReason::EmptyChoice),
        Just(ShortfallReason::DepthLimitExceeded),
        Just(ShortfallReason::NodeLimitExceeded),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9._-]{1,12}".prop_map(ParamVal::Str),
        any::<i64>().prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z]{1,6}", 0..=4).prop_map(ParamVal::StrList),
    ]
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,14}"
}

fn arb_non_ambient_impurity() -> impl Strategy<Value = ImpurityKind> {
    prop_oneof![
        Just(ImpurityKind::Nondeterministic),
        Just(ImpurityKind::StateWrite),
        Just(ImpurityKind::ExternalIo),
        Just(ImpurityKind::CrossAppBridge),
        Just(ImpurityKind::Unknown),
    ]
}

proptest! {
    /// `CapStateEvent::from_outcome` returns `None` for `Unsatisfied` outcomes.
    #[test]
    fn cap_state_from_unsatisfied_is_none(
        cap in arb_ident(),
        reason in arb_reason(),
    ) {
        let outcome = EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                cap,
                param: None,
                reason,
                detail: String::from("shortfall"),
            },
        };
        prop_assert!(CapStateEvent::from_outcome(&outcome).is_none());
    }

    /// `CapStateEvent::from_outcome` preserves granted/optional sets and round-trips through JSON.
    #[test]
    fn cap_state_satisfied_round_trip_and_accessors(
        digest in any::<[u8; 32]>(),
        cap_name in arb_ident(),
        param_key in arb_ident(),
        param_val in arb_param_val(),
        opt_granted_id in arb_ident(),
        opt_denied_id in arb_ident(),
        deny_reason in arb_reason(),
    ) {
        prop_assume!(opt_granted_id != opt_denied_id);

        let mut params = BTreeMap::new();
        params.insert(param_key.clone(), param_val.clone());

        let mut granted = BTreeMap::new();
        granted.insert(
            cap_name.clone(),
            NarrowedCapGrant {
                cap: cap_name.clone(),
                params: params.clone(),
            },
        );

        let optional_status = vec![
            OptionalResolution {
                id: opt_granted_id.clone(),
                granted: true,
                grants: BTreeMap::new(),
                degrade_note: None,
                shortfall: None,
            },
            OptionalResolution {
                id: opt_denied_id.clone(),
                granted: false,
                grants: BTreeMap::new(),
                degrade_note: Some(String::from("fallback active")),
                shortfall: Some(ShortfallNode::Atom {
                    cap: String::from("optional.cap"),
                    param: None,
                    reason: deny_reason,
                    detail: String::from("not offered"),
                }),
            },
        ];

        let outcome = EvalOutcome::Satisfied {
            granted,
            optional_status,
            agreement_digest: digest,
        };

        let event = match CapStateEvent::from_outcome(&outcome) {
            Some(ev) => ev,
            None => return Err(TestCaseError::fail("satisfied outcome must produce CapStateEvent")),
        };

        prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
        prop_assert_eq!(event.version, CAP_STATE_VERSION);
        prop_assert_eq!(event.granted_count(), 1);
        prop_assert_eq!(event.optional_count(), 2);
        prop_assert!(event.cap_granted(&cap_name));
        prop_assert_eq!(event.granted_params(&cap_name), Some(&params));
        prop_assert!(event.optional_granted(&opt_granted_id));
        prop_assert!(!event.optional_granted(&opt_denied_id));
        prop_assert_eq!(event.optional_reason(&opt_denied_id), Some(deny_reason));
        prop_assert_eq!(event.optional_degrade_note(&opt_denied_id), Some("fallback active"));

        let json = match event.to_json() {
            Ok(text) => text,
            Err(err) => return Err(TestCaseError::fail(format!("to_json failed: {err}"))),
        };
        let parsed = match CapStateEvent::from_json(&json) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("from_json failed: {err}"))),
        };
        prop_assert_eq!(parsed, event);
    }

    /// `CapStateEvent::from_json` fails closed on wrong kind, unsupported version, or contradictory optional clauses.
    #[test]
    fn cap_state_from_json_rejects_invalid_envelopes(
        bad_kind in "other_[a-z]{2,8}",
        bad_version in (CAP_STATE_VERSION + 1)..=(CAP_STATE_VERSION + 100),
        reason in arb_reason(),
    ) {
        let wrong_kind = CapStateEvent {
            agreement_hash: String::from("deadbeef"),
            granted: BTreeMap::new(),
            kind: bad_kind.clone(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = wrong_kind.to_json() {
            match CapStateEvent::from_json(&json) {
                Err(CapStateError::WrongKind(k)) => prop_assert_eq!(k, bad_kind),
                other => return Err(TestCaseError::fail(format!("expected WrongKind, got {other:?}"))),
            }
        }

        let wrong_ver = CapStateEvent {
            agreement_hash: String::from("deadbeef"),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: bad_version,
        };
        if let Ok(json) = wrong_ver.to_json() {
            match CapStateEvent::from_json(&json) {
                Err(CapStateError::UnsupportedVersion(v)) => prop_assert_eq!(v, bad_version),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected UnsupportedVersion, got {other:?}"
                    )));
                }
            }
        }

        let mut bad_opt = BTreeMap::new();
        bad_opt.insert(
            String::from("opt1"),
            CapStateOptional {
                granted: true,
                reason: Some(reason),
                degrade_note: None,
            },
        );
        let contradictory = CapStateEvent {
            agreement_hash: String::from("deadbeef"),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: bad_opt,
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = contradictory.to_json() {
            prop_assert!(CapStateEvent::from_json(&json).is_err());
        }
    }

    /// `first_reason` returns the leftmost atom reason in `AllOfFailed` trees and `None` on empty trees.
    #[test]
    fn first_reason_returns_leftmost_atom_reason(
        first in arb_reason(),
        second in arb_reason(),
    ) {
        let empty = ShortfallNode::AllOfFailed {
            children: Vec::new(),
        };
        prop_assert_eq!(first_reason(&empty), None);

        let tree = ShortfallNode::AllOfFailed {
            children: vec![
                ShortfallNode::AllOfFailed {
                    children: Vec::new(),
                },
                ShortfallNode::Atom {
                    cap: String::from("a"),
                    param: None,
                    reason: first,
                    detail: String::from("first"),
                },
                ShortfallNode::Atom {
                    cap: String::from("b"),
                    param: None,
                    reason: second,
                    detail: String::from("second"),
                },
            ],
        };
        prop_assert_eq!(first_reason(&tree), Some(first));
    }

    /// Uncertified `UsedCaps` scans are always refused by `verify_factory_discreetness`.
    #[test]
    fn uncertified_used_caps_always_refused_for_discreetness(
        declared in prop::collection::btree_set(arb_ident(), 0..=5),
        partial in any::<bool>(),
    ) {
        let mut entry_points = BTreeSet::new();
        entry_points.insert(String::from("main"));

        // Pick at most one valid catalog capability so `UsedCaps::new` succeeds.
        let mut used = BTreeSet::new();
        if let Some(first_cap) = default_ceiling_names().into_iter().next() {
            used.insert(first_cap);
        }

        let record = match UsedCaps::new(used, false, entry_points, partial, BTreeSet::new()) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("UsedCaps::new failed: {err}"))),
        };
        prop_assert_eq!(
            verify_factory_discreetness(&record, &declared),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );
    }

    /// `sense_key_projection` accepts pure + `AmbientRead` partitions and refuses any other impurity kind.
    #[test]
    fn sense_key_projection_accepts_ambient_read_and_refuses_others(
        pure_caps in prop::collection::btree_set(arb_ident(), 0..=4),
        ambient_caps in prop::collection::btree_set(arb_ident(), 0..=4),
        bad_cap in arb_ident(),
        bad_kind in arb_non_ambient_impurity(),
    ) {
        let mut ambient_impurities = BTreeMap::new();
        for cap in &ambient_caps {
            ambient_impurities.insert(cap.clone(), ImpurityKind::AmbientRead);
        }
        let ok_partition = PurityPartition {
            used_pure: pure_caps.clone(),
            used_impure: ambient_caps.clone(),
            impurities: ambient_impurities.clone(),
            certified: true,
            certified_pure: ambient_caps.is_empty(),
            derived_level: PurityLevel::L4GraphContained,
        };
        prop_assert_eq!(
            sense_key_projection(&ok_partition),
            Ok(SenseKeyProjection {
                read_only: ambient_caps.clone(),
            })
        );

        // Injecting any non-AmbientRead impure capability must fail closed.
        let mut bad_impure = ambient_caps;
        bad_impure.insert(bad_cap.clone());
        let mut bad_impurities = ambient_impurities;
        bad_impurities.insert(bad_cap.clone(), bad_kind);
        let bad_partition = PurityPartition {
            used_pure: pure_caps,
            used_impure: bad_impure,
            impurities: bad_impurities,
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        prop_assert_eq!(
            sense_key_projection(&bad_partition),
            Err(SenseKeyRefusal {
                capability: bad_cap,
                kind: bad_kind,
            })
        );
    }
}
