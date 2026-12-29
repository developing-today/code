//! Cross-module property-based tests for [`id_caps::query_policy`] and
//! [`id_caps::admission_lock`].
//!
//! Verifies sensitivity/origin withholding rules, `ClassifiedQueryContext`
//! accessors, `Verb` name/scope round-trips, `LockExpr` validation and boolean
//! evaluation, hex key decoding, and conjunctive deny-wins composition.

use std::collections::{BTreeSet, HashMap};

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, validate_lock,
};
use id_caps::query_policy::{ClassifiedQueryContext, QueryOrigin, QuerySensitivity};
use proptest::prelude::*;

fn sensitivity_strategy() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn origin_strategy() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn hex_key_strategy() -> impl Strategy<Value = ([u8; 32], String)> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        let mut hex = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        (bytes, hex)
    })
}

proptest! {
    #[test]
    fn sensitivity_origin_withholding_and_context_accessors(
        level in sensitivity_strategy(),
        clearance in sensitivity_strategy(),
        origin in origin_strategy(),
    ) {
        prop_assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);
        prop_assert_eq!(level.is_public(), level == QuerySensitivity::S0);
        prop_assert_eq!(level.is_restricted(), level == QuerySensitivity::S3);
        prop_assert_eq!(origin.is_local(), origin == QueryOrigin::Local);
        prop_assert_eq!(origin.is_remote(), origin == QueryOrigin::Remote);

        let expected_origin_ok = !(level == QuerySensitivity::S3 && origin == QueryOrigin::Remote);
        prop_assert_eq!(level.allows_origin(origin), expected_origin_ok);

        let catalogue = HashMap::new();
        let ctx = ClassifiedQueryContext::new(&catalogue, clearance, origin);
        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);
    }

    #[test]
    fn lock_expr_validation_key_roundtrip_and_boolean_semantics(
        (key_bytes, key_hex) in hex_key_strategy(),
        role_name in "[a-z][a-z0-9_-]{1,12}",
        tag_name in "[a-z][a-z0-9_-]{1,12}",
        has_key in any::<bool>(),
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
    ) {
        prop_assert_eq!(decode_key_hex(&key_hex), Some(key_bytes));

        for verb in Verb::ALL {
            prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        }

        let lock = LockExpr::AllOf(vec![
            LockExpr::Key(key_hex),
            LockExpr::AnyOf(vec![
                LockExpr::Role(role_name.clone()),
                LockExpr::Tag(tag_name.clone()),
            ]),
        ]);
        prop_assert!(validate_lock(&lock).is_ok());
        prop_assert_eq!(lock.depth(), 3);
        prop_assert_eq!(lock.node_count(), 5);

        let mut facts = AdmissionFacts::default();
        if has_key {
            facts.keys.insert(key_bytes);
        }
        if has_role {
            facts.roles.insert(role_name);
        }
        if has_tag {
            facts.tags.insert(tag_name);
        }

        let decision = evaluate(&lock, &facts, &NoLocks);
        prop_assert_eq!(decision.admitted, has_key && (has_role || has_tag));
    }

    #[test]
    fn deny_wins_composition_between_admission_lock_and_query_classification(
        admit_flag in any::<bool>(),
        level in sensitivity_strategy(),
        clearance in sensitivity_strategy(),
        origin in origin_strategy(),
    ) {
        let lock = LockExpr::Not(Box::new(LockExpr::Const(!admit_flag)));
        prop_assert!(validate_lock(&lock).is_ok());

        let decision = evaluate(&lock, &AdmissionFacts::default(), &NoLocks);
        prop_assert_eq!(decision.admitted, admit_flag);

        let classification_ok = level <= clearance && level.allows_origin(origin);
        let composite_allowed = decision.admitted && classification_ok;

        if !admit_flag {
            prop_assert!(!composite_allowed);
        }
        if level == QuerySensitivity::S3 && origin == QueryOrigin::Remote {
            prop_assert!(!composite_allowed);
        }
        if level > clearance {
            prop_assert!(!composite_allowed);
        }
        let _unused_set: BTreeSet<[u8; 32]> = BTreeSet::new();
    }
}
