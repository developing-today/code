//! Cross-module property-based tests for `tags`, `numeric_registry`,
//! and `port_adapter` (Phase 8 completion, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::numeric_value::{
    BigInt, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue,
};
use id_core::port::{Port, PortError};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use id_store::tags::{TAG_DISPLAY_MAX_BYTES, TagValue, parse_search_query};
use proptest::prelude::*;

fn atomic_scope_strategy() -> impl Strategy<Value = AtomicScope> {
    prop_oneof![
        Just(AtomicScope::SingleRecord),
        Just(AtomicScope::SingleNamespace),
        Just(AtomicScope::WholeDatabase),
    ]
}

fn commit_outcome_strategy() -> impl Strategy<Value = CommitOutcome> {
    prop_oneof![
        Just(CommitOutcome::Committed),
        Just(CommitOutcome::NotCommitted),
        Just(CommitOutcome::Unknown),
    ]
}

proptest! {
    #[test]
    fn prop_tag_value_utf8_binary_truncation_and_query_determinism(
        text in ".*{0,96}",
        raw in prop::collection::vec(any::<u8>(), 0..=96),
        max_len in 0usize..=128,
        query in "[a-z0-9: _-]{0,48}",
    ) {
        prop_assert_eq!(TAG_DISPLAY_MAX_BYTES, 256);

        let tv_str = TagValue::from_string(text.clone());
        prop_assert!(tv_str.is_utf8(), "assertion failed");
        prop_assert_eq!(tv_str.as_str(), Some(text.as_str()));
        prop_assert_eq!(tv_str.as_bytes(), text.as_bytes());
        prop_assert_eq!(tv_str.display_lossy(), text.clone());
        prop_assert!(tv_str == text.as_str(), "assertion failed");

        let trunc_str = tv_str.display_truncated(max_len);
        if text.len() <= max_len {
            prop_assert_eq!(trunc_str, text.clone());
        } else {
            prop_assert!(trunc_str.ends_with("..."), "assertion failed");
        }
        prop_assert_eq!(tv_str.into_bytes(), text.into_bytes());

        // Arbitrary (possibly non-UTF-8) bytes never panic on display/truncation/JSON.
        let tv_bin = TagValue::from_bytes(raw.clone());
        prop_assert_eq!(tv_bin.as_bytes(), raw.as_slice());
        let _ = tv_bin.display_truncated(max_len);
        let _ = tv_bin.to_string();
        prop_assert!(serde_json::to_string(&tv_bin).is_ok(), "assertion failed");

        // Search query parser is deterministic on arbitrary inputs.
        let q1 = parse_search_query(&query);
        let q2 = parse_search_query(&query);
        prop_assert_eq!(q1, q2);
    }

    #[test]
    fn prop_numeric_registry_kind_mask_and_budget_enforcement(
        n in any::<i64>(),
        exp in -20i64..=20i64,
        mask in 0u8..=7u8,
        oversized_len in 9usize..=24usize,
    ) {
        prop_assert_eq!(POLICY_VERSION, 1);
        prop_assert_eq!(
            ALL_KINDS,
            (1 << KIND_INTEGER) | (1 << KIND_DECIMAL) | (1 << KIND_BINARY_FLOAT)
        );

        let ordered = NumericRegistry::new(NumericNamespacePolicy::ordered());
        let int_val = NumericValue::integer(BigInt::from_i64(n));
        let dec_val = NumericValue::decimal(&BigInt::from_i64(n), &BigInt::from_i64(exp));
        let admitted_int = ordered.admit(int_val.clone()).unwrap();
        prop_assert_eq!(admitted_int.value(), &int_val);
        let admitted_dec = ordered.admit(dec_val.clone()).unwrap();
        prop_assert_eq!(admitted_dec.value(), &dec_val);

        // Kind mask enforcement matches bitmask exactly.
        let custom = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            mask,
            NumericLimits::default(),
        ));
        let int_allowed = (mask & (1 << KIND_INTEGER)) != 0;
        match custom.admit(int_val) {
            Ok(_) => prop_assert!(int_allowed, "assertion failed"),
            Err(err) => {
                prop_assert!(!int_allowed, "assertion failed");
                prop_assert_eq!(err.clone(), NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER });
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }
        let dec_allowed = (mask & (1 << KIND_DECIMAL)) != 0;
        match custom.admit(dec_val) {
            Ok(_) => prop_assert!(dec_allowed, "assertion failed"),
            Err(err) => {
                prop_assert!(!dec_allowed, "assertion failed");
                prop_assert_eq!(err.clone(), NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL });
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }

        // Operational budget rejects values exceeding max_magnitude_bytes.
        let tight = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            ALL_KINDS,
            NumericLimits {
                max_magnitude_bytes: 8,
            },
        ));
        let big_bytes = vec![0xffu8; oversized_len];
        let big_val = NumericValue::integer(BigInt::from_be_magnitude(false, &big_bytes));
        let err = tight.admit(big_val).unwrap_err();
        prop_assert!(matches!(err, NumericRegistryError::Numeric(_)), "assertion failed");
        prop_assert_eq!(err.code(), "resource_limit");
    }

    #[test]
    fn prop_port_adapter_profiles_scopes_write_policies_and_outcomes(
        scope in atomic_scope_strategy(),
        cond_met in any::<bool>(),
        reported in commit_outcome_strategy(),
        readback in prop::option::of(any::<bool>()),
        policy_tok in "[a-z][a-z0-9_-]{1,16}",
        other_tok in "[a-z][a-z0-9_-]{1,16}",
    ) {
        prop_assert!(AtomicScope::SingleRecord < AtomicScope::SingleNamespace, "assertion failed");
        prop_assert!(AtomicScope::SingleNamespace < AtomicScope::WholeDatabase, "assertion failed");
        prop_assert_eq!(AtomicScope::SingleRecord.required_capability(), None);
        prop_assert_eq!(
            AtomicScope::SingleNamespace.required_capability(),
            Some(TXN_MULTI_RECORD)
        );
        prop_assert_eq!(
            AtomicScope::WholeDatabase.required_capability(),
            Some(TXN_WHOLE_DATABASE)
        );

        // Local redb profile: WholeDatabase atomic, definitive outcomes, enforces write policies.
        let redb = redb_profile().with_enforced_write_policies([policy_tok.clone(), policy_tok.clone()]);
        prop_assert!(redb.is_local(), "assertion failed");
        prop_assert_eq!(redb.descriptor().resource_id, "redb");
        prop_assert_eq!(redb.atomic_scope(), AtomicScope::WholeDatabase);
        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert_eq!(redb.enforced_write_policies().len(), 1);
        prop_assert!(redb.check_write_policy(&policy_tok).is_ok(), "assertion failed");
        if other_tok != policy_tok {
            prop_assert!(matches!(
                redb.check_write_policy(&other_tok),
                Err(PortError::UnenforceableWritePolicy { .. })
            ), "assertion failed");
        }
        prop_assert!(redb.declares_scope(scope, cond_met), "assertion failed");
        prop_assert!(redb.check_commit(scope, cond_met).is_ok(), "assertion failed");
        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        // Hosted Turso profile: SingleNamespace default, WholeDatabase conditional, readback resolution.
        let turso = turso_profile();
        prop_assert!(!turso.is_local(), "assertion failed");
        prop_assert_eq!(turso.descriptor().resource_id, "turso-libsql-http");
        prop_assert_eq!(turso.atomic_scope(), AtomicScope::SingleNamespace);
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);
        prop_assert!(turso.check_write_policy(&other_tok).is_ok(), "assertion failed");

        match (scope, cond_met) {
            (AtomicScope::WholeDatabase, false) => {
                prop_assert!(!turso.declares_scope(scope, false), "assertion failed");
                prop_assert!(matches!(
                    turso.check_commit(scope, false),
                    Err(PortError::Conditional { .. })
                ), "assertion failed");
            }
            _ => {
                prop_assert!(turso.declares_scope(scope, cond_met), "assertion failed");
                prop_assert!(turso.check_commit(scope, cond_met).is_ok(), "assertion failed");
            }
        }

        let resolved = turso.resolve_outcome(reported, readback);
        match (reported, readback) {
            (CommitOutcome::Unknown, Some(true)) => prop_assert_eq!(resolved, CommitOutcome::Committed),
            (CommitOutcome::Unknown, Some(false)) => prop_assert_eq!(resolved, CommitOutcome::NotCommitted),
            (CommitOutcome::Unknown, None) => prop_assert_eq!(resolved, CommitOutcome::Unknown),
            (known, _) => prop_assert_eq!(resolved, known),
        }
    }
}
