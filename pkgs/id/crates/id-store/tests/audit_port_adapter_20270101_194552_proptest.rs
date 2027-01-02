//! Property-based audit suite for `id_store::port_adapter` (run `20270101-194552`).
//!
//! Audited module: `pkgs/id/crates/id-store/src/port_adapter.rs`
//! Telemetry: model `Gemini` (runtime exposes only the generic name `Gemini`),
//! UTC `2027-01-01T19:45:52Z`, `America/Chicago` `2027-01-01T13:45:52-06:00`,
//! seed `Gemini|2027-01-01T19:45:52Z|2027-01-01T13:45:52-06:00`.
//!
//! Complementary coverage beyond existing `port_adapter` tests:
//! - Chained vs. single-batch `with_enforced_write_policies` first-seen order
//!   preservation, idempotence, and Unicode/whitespace/case exactness.
//! - Exact `PortError::UnenforceableWritePolicy` and `PortError::Conditional`
//!   payload checks (including `PortKind::RecordStore` and condition string).
//! - `declares_scope` monotonicity in both `AtomicScope` and `condition_met`.
//! - `resolve_outcome` idempotence and pinning of the doc-vs-code gap on
//!   `CommitAmbiguity::Definitive` when passed `CommitOutcome::Unknown`.
//! - `Port` / `RecordStorePort` trait surface and `SemanticGuarantees`
//!   invariants for both `redb_profile()` and `turso_profile()`.
//!
//! Refs #10174, #9110, #9082, #10160, #22060, #4405, #20785.

use std::collections::BTreeSet;

use id_core::port::{
    CapabilityId, PORT_CONTRACT_VERSION, Port, PortError, PortKind, RecordStorePort,
};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, StoreProfile, TXN_MULTI_RECORD,
    TXN_WHOLE_DATABASE, redb_profile, turso_profile,
};
use proptest::prelude::*;

fn assert_record_store_port<T: RecordStorePort>(_port: &T) {}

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

fn arb_policy_token() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(" ".to_owned()),
        Just("policy-a".to_owned()),
        Just("POLICY-A".to_owned()),
        Just(" policy-a ".to_owned()),
        "[a-zA-Z0-9._:\\- ]{0,24}",
        ".{0,16}",
    ]
}

fn expected_first_seen_dedup(tokens: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for tok in tokens {
        if seen.insert(tok.clone()) {
            out.push(tok.clone());
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Chaining `with_enforced_write_policies` one token at a time yields the
    /// exact same first-seen deduplicated sequence as passing the full slice
    /// once, and re-applying the same slice is idempotent.
    #[test]
    fn with_enforced_write_policies_order_preserving_and_idempotent(
        tokens in prop::collection::vec(arb_policy_token(), 0..24),
        is_local in any::<bool>(),
    ) {
        let base: StoreProfile = if is_local { redb_profile() } else { turso_profile() };
        let batch = base.clone().with_enforced_write_policies(tokens.clone());
        let repeated = batch.clone().with_enforced_write_policies(tokens.clone());

        let mut chained = base;
        for tok in &tokens {
            chained = chained.with_enforced_write_policies([tok.clone()]);
        }

        let expected = expected_first_seen_dedup(&tokens);
        prop_assert_eq!(batch.enforced_write_policies(), expected.as_slice());
        prop_assert_eq!(chained.enforced_write_policies(), batch.enforced_write_policies());
        prop_assert_eq!(repeated, batch);
    }

    /// `enforces_write_policy` performs exact string matching (no trimming or
    /// case-folding), and `check_write_policy` returns the exact typed error
    /// payload on local adapters while always allowing hosted adapters.
    #[test]
    fn write_policy_exact_matching_and_error_payload(
        declared in prop::collection::vec(arb_policy_token(), 0..12),
        query in arb_policy_token(),
    ) {
        let local = redb_profile().with_enforced_write_policies(declared.clone());
        let hosted = turso_profile().with_enforced_write_policies(declared.clone());

        let is_declared = declared.iter().any(|item| item == &query);
        prop_assert_eq!(local.enforces_write_policy(&query), is_declared);
        prop_assert_eq!(hosted.enforces_write_policy(&query), is_declared);

        if is_declared {
            prop_assert_eq!(local.check_write_policy(&query), Ok(()));
        } else {
            prop_assert_eq!(
                local.check_write_policy(&query),
                Err(PortError::UnenforceableWritePolicy {
                    policy: query.clone(),
                    port: PortKind::RecordStore,
                })
            );
        }

        // Hosted adapters bypass local write-policy refusal even when undeclared.
        prop_assert_eq!(hosted.check_write_policy(&query), Ok(()));
    }

    /// `declares_scope` is monotone in both `condition_met` (`false` implies
    /// `true`) and `AtomicScope` (wider implies narrower), and `check_commit`
    /// reports the exact `PortError::Conditional` condition string when unmet.
    #[test]
    fn declares_scope_monotonic_and_check_commit_payload_exact(
        s1 in arb_scope(),
        s2 in arb_scope(),
        condition_met in any::<bool>(),
        use_redb in any::<bool>(),
    ) {
        let profile = if use_redb { redb_profile() } else { turso_profile() };

        // Monotonic in condition_met.
        if profile.declares_scope(s1, false) {
            prop_assert!(profile.declares_scope(s1, true));
        }

        // Monotonic in AtomicScope ordering.
        if s1 <= s2 && profile.declares_scope(s2, condition_met) {
            prop_assert!(profile.declares_scope(s1, condition_met));
        }

        let check = profile.check_commit(s1, condition_met);
        prop_assert_eq!(check.is_ok(), profile.declares_scope(s1, condition_met));

        if let Some((cond_scope, cond_text)) = profile.conditional_atomic_scope() {
            if s1 > profile.atomic_scope() && s1 <= cond_scope && !condition_met {
                let expected_cap = s1.required_capability().unwrap_or(TXN_MULTI_RECORD);
                prop_assert_eq!(
                    check,
                    Err(PortError::Conditional {
                        capability: expected_cap,
                        condition: cond_text.to_owned(),
                    })
                );
            }
        }
    }

    /// `resolve_outcome` is idempotent under a fixed `readback` argument, and
    /// pins the current behavior of `CommitAmbiguity::Definitive` passing
    /// `CommitOutcome::Unknown` through unchanged (logged in PROPOSED_ISSUES).
    #[test]
    fn resolve_outcome_idempotent_and_definitive_passthrough(
        outcome in arb_outcome(),
        readback in any::<Option<bool>>(),
        use_redb in any::<bool>(),
    ) {
        let profile = if use_redb { redb_profile() } else { turso_profile() };
        let once = profile.resolve_outcome(outcome, readback);
        let twice = profile.resolve_outcome(once, readback);
        prop_assert_eq!(twice, once);

        if profile.commit_ambiguity() == CommitAmbiguity::Definitive {
            // Current implementation returns `outcome` verbatim, including
            // `CommitOutcome::Unknown`, despite the doc comment stating a
            // definitive profile never reports `Unknown`.
            prop_assert_eq!(once, outcome);
        }
    }
}

#[test]
fn profile_descriptors_and_record_store_port_contract_invariants() {
    let redb = redb_profile();
    let turso = turso_profile();

    assert_record_store_port(&redb);
    assert_record_store_port(&turso);

    assert!(redb.is_local());
    assert!(!turso.is_local());
    assert_eq!(redb.atomic_scope(), AtomicScope::WholeDatabase);
    assert_eq!(turso.atomic_scope(), AtomicScope::SingleNamespace);
    assert_eq!(redb.conditional_atomic_scope(), None);
    assert!(matches!(
        turso.conditional_atomic_scope(),
        Some((AtomicScope::WholeDatabase, _))
    ));
    assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
    assert_eq!(
        turso.commit_ambiguity(),
        CommitAmbiguity::UnknownUntilReadback
    );
    assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
    assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);

    for (profile, expected_id, expected_scope) in [
        (&redb, "redb", "local"),
        (&turso, "turso-libsql-http", "hosted"),
    ] {
        let desc = profile.descriptor();
        assert_eq!(desc.kind, PortKind::RecordStore);
        assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
        assert_eq!(desc.resource_id, expected_id);
        assert_eq!(desc.scope, expected_scope);
        assert!(desc.required_capabilities.is_empty());
        assert_eq!(
            desc.optional_capabilities,
            vec![CapabilityId::SCAN, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE]
        );
        assert!(!desc.guarantees.ordered);
        assert!(desc.guarantees.durable);
        assert!(desc.guarantees.atomic_commit);
        assert!(!desc.guarantees.atomic_outbox);
        assert!(!desc.guarantees.exactly_once);
        assert!(profile.enforced_write_policies().is_empty());
    }
}
