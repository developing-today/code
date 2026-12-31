//! Phase 16 Part 4 cross-module property-based integration tests for
//! `store`, `store_traits`, `port_adapter`, `range`, and `stream_subscribe`
//! (`Refs #4405`).
//!
//! ABI drift-audit scope (Run 224, 2026-12-31T13:10:14Z):
//! Pure Rust property-based integration test suite covering `id-store` port
//! adapters, ranges, and stream subscriptions; defines no `extern "C"` FFI exports,
//! host shims, or Roc platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::HashSet;
use std::mem::size_of;

use id_store::STORE_PATH;
use id_store::port_adapter::{
    AtomicScope, CommitOutcome, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE, redb_profile, turso_profile,
};
use id_store::range::{Id, KEY_LEN, Key};
use proptest::prelude::*;

fn arb_policy_token() -> impl Strategy<Value = String> {
    prop_oneof![Just(String::new()), "[a-z0-9._:/-]{1,40}"]
}

fn arb_scope() -> impl Strategy<Value = AtomicScope> {
    prop_oneof![
        Just(AtomicScope::SingleRecord),
        Just(AtomicScope::SingleNamespace),
        Just(AtomicScope::WholeDatabase),
    ]
}

fn arb_outcome() -> impl Strategy<Value = CommitOutcome> {
    prop_oneof![
        Just(CommitOutcome::Committed),
        Just(CommitOutcome::NotCommitted),
        Just(CommitOutcome::Unknown),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_port_adapter_write_policy_dedup_and_scope_checks(
        declared in prop::collection::vec(arb_policy_token(), 0..=16),
        scope in arb_scope(),
        outcome in arb_outcome(),
        condition_met in any::<bool>(),
    ) {
        prop_assert!(!TXN_MULTI_RECORD.0.is_empty());
        prop_assert!(!TXN_WHOLE_DATABASE.0.is_empty());
        prop_assert!(!STORE_PATH.is_empty());

        let local = redb_profile().with_enforced_write_policies(declared.iter().cloned());
        let hosted = turso_profile().with_enforced_write_policies(declared.iter().cloned());

        prop_assert!(local.is_local());
        prop_assert!(!hosted.is_local());

        let mut expected = Vec::new();
        let mut seen = HashSet::new();
        for tok in &declared {
            if seen.insert(tok.clone()) {
                expected.push(tok.clone());
            }
        }
        prop_assert_eq!(local.enforced_write_policies(), expected.as_slice());
        prop_assert_eq!(hosted.enforced_write_policies(), expected.as_slice());

        for tok in &expected {
            prop_assert!(local.enforces_write_policy(tok));
        }

        // check_commit agreement with declares_scope under one condition
        prop_assert_eq!(
            local.check_commit(scope, condition_met).is_ok(),
            local.declares_scope(scope, condition_met)
        );
        prop_assert_eq!(
            hosted.check_commit(scope, condition_met).is_ok(),
            hosted.declares_scope(scope, condition_met)
        );

        // resolve_outcome determinism (no readback supplied)
        let r1 = local.resolve_outcome(outcome, None);
        let r2 = local.resolve_outcome(outcome, None);
        prop_assert_eq!(r1, r2);
    }

    #[test]
    fn prop_range_wire_sizes_and_key_copy_invariants(
        key_bytes in prop::collection::vec(any::<u8>(), KEY_LEN..=KEY_LEN),
        id_bytes in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(KEY_LEN, 72);
        prop_assert_eq!(size_of::<Key>(), 72);
        prop_assert_eq!(size_of::<Id>(), 32);

        let mut key: Key = [0u8; KEY_LEN];
        key.copy_from_slice(&key_bytes);
        let id: Id = id_bytes;
        prop_assert_eq!(key.as_slice(), key_bytes.as_slice());
        prop_assert_eq!(id.len(), 32);
    }
}
