//! Cross-module property-based tests for `admission_lock`, `parcel`,
//! and `query_policy` (`20261225-035317z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T03:53:17Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T21:53:17-06:00`
//! - Randomization seed: `Gemini|2026-12-25T03:53:17Z|2026-12-24T21:53:17-06:00`

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, scope_by_name,
    validate_lock,
};
use id_caps::parcel::{
    MAX_PARCEL_ID_BYTES, ParcelMap, ParcelPolicy, ParcelRecord, control_purpose, domain_ref,
    parcel_id_valid, room_id_valid,
};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_core::graph::query::GraphReadPolicy;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn to_hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

struct ConstAuthority {
    allow: bool,
    generation: u64,
}

impl GraphReadPolicy for ConstAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_admission_lock_hex_roundtrip_boolean_laws_and_verb_scope(
        key_bytes in any::<[u8; 32]>(),
        a_val in any::<bool>(),
        b_val in any::<bool>(),
    ) {
        let hex = to_hex_lower(&key_bytes);
        prop_assert_eq!(decode_key_hex(&hex), Some(key_bytes));
        prop_assert_eq!(decode_key_hex(&hex.to_ascii_uppercase()), Some(key_bytes));
        prop_assert_eq!(decode_key_hex("not-hex"), None);

        let expr_and = LockExpr::AllOf(vec![LockExpr::Const(a_val), LockExpr::Const(b_val)]);
        let expr_or = LockExpr::AnyOf(vec![LockExpr::Const(a_val), LockExpr::Const(b_val)]);
        let expr_not = LockExpr::Not(Box::new(LockExpr::Const(a_val)));

        prop_assert!(validate_lock(&expr_and).is_ok());
        prop_assert!(validate_lock(&expr_or).is_ok());
        prop_assert!(validate_lock(&expr_not).is_ok());

        let facts = AdmissionFacts::default();
        let res_and = evaluate(&expr_and, &facts, &NoLocks);
        let res_or = evaluate(&expr_or, &facts, &NoLocks);
        let res_not = evaluate(&expr_not, &facts, &NoLocks);

        prop_assert_eq!(res_and.admitted, a_val && b_val);
        prop_assert_eq!(res_or.admitted, a_val || b_val);
        prop_assert_eq!(res_not.admitted, !a_val);

        // Recognized scope names decode and verbs stay distinct.
        prop_assert!(scope_by_name("join").is_some());
        prop_assert!(scope_by_name("nonexistent_scope_035317z").is_none());
        prop_assert_ne!(Verb::Enter, Verb::Delegate);
    }

    #[test]
    fn prop_parcel_id_validation_containment_and_domain_refs(
        parent_id in "[a-z][a-z0-9_-]{1,14}",
        child_suffix in "[a-z0-9]{1,8}",
        room_a in "[a-z][a-z0-9_-]{1,12}",
        room_b in "ext_[a-z0-9]{1,10}",
        world_id in "[a-z][a-z0-9-]{1,14}",
    ) {
        let child_id = format!("{parent_id}-{child_suffix}");
        prop_assert!(parcel_id_valid(&parent_id));
        prop_assert!(parcel_id_valid(&child_id));
        prop_assert!(room_id_valid(&room_a));
        prop_assert!(room_id_valid(&room_b));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!parcel_id_valid(&"x".repeat(MAX_PARCEL_ID_BYTES + 1)));

        prop_assert!(control_purpose(&world_id, &parent_id).contains(&parent_id));
        prop_assert!(domain_ref(&parent_id).contains(&parent_id));

        let parent = ParcelRecord {
            id: parent_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };
        let valid_child = ParcelRecord {
            id: child_id.clone(),
            parent: Some(parent_id.clone()),
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };
        let map = ParcelMap::new(vec![parent.clone(), valid_child]);
        prop_assert!(map.is_ok());

        // Child claiming a room outside its parent must be rejected.
        let invalid_child = ParcelRecord {
            id: child_id,
            parent: Some(parent_id),
            rooms: BTreeSet::from([room_a, room_b]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(ParcelMap::new(vec![parent, invalid_child]).is_err());
    }

    #[test]
    fn prop_query_policy_deny_wins_s2_default_and_remote_s3_block(
        graph_byte in 1_u8..=250_u8,
        label_present in any::<bool>(),
        label in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        authority_allow in any::<bool>(),
        generation in 0_u64..10_000_u64,
    ) {
        let g = LogicalGraphId::new([graph_byte; 32]);
        let mut classifications = HashMap::new();
        if label_present {
            classifications.insert(g, label);
        }

        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);
        let effective = if label_present {
            label
        } else {
            QuerySensitivity::S2
        };
        prop_assert_eq!(ctx.effective_sensitivity(&g), effective);
        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);

        let expected_class_ok = effective <= clearance
            && !(effective == QuerySensitivity::S3 && origin == QueryOrigin::Remote);
        prop_assert_eq!(ctx.permits_classification(&g), expected_class_ok);

        let auth = ConstAuthority {
            allow: authority_allow,
            generation,
        };
        let policy = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &classifications,
            clearance,
            origin,
        };
        // Current contract (query_policy.rs `authority_generation`): the
        // classified policy's generation is a SHA-256 fingerprint of the
        // wrapped authority generation, clearance, origin, and the
        // classification catalogue — a reclassification must advance it —
        // not the wrapped generation verbatim.
        let same_policy = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &classifications,
            clearance,
            origin,
        };
        prop_assert_eq!(policy.authority_generation(), same_policy.authority_generation());
        let bumped_auth = ConstAuthority {
            allow: authority_allow,
            generation: generation.wrapping_add(1),
        };
        let bumped_policy = ClassifiedGraphPolicy {
            authority: &bumped_auth,
            classifications: &classifications,
            clearance,
            origin,
        };
        prop_assert_ne!(policy.authority_generation(), bumped_policy.authority_generation());
        prop_assert_eq!(policy.may_read(&g), authority_allow && expected_class_ok);
    }
}
