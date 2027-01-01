//! Pass-5 property-based audit tests for `id_store::name_candidates` (Refs #30372).
//!
//! Validates:
//! - `NamePath::new` original-spelling preservation across `Exact` and `NfkcCaseFold`,
//!   empty-path rejection, and case-fold lookup semantics.
//! - `NameCandidate::sign` / `verify` / `canonical_bytes` / `candidate_id` determinism
//!   and `MAX_LABEL_BYTES` / empty-label bounds for `source` and `scope`.
//! - `NameCandidateStore` collision preservation, permutation-invariant deterministic
//!   ordering by `candidate_id`, and `authorized_signers` filtering.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use proptest::prelude::*;

fn arb_component() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9._/-]{1,24}"
}

proptest! {
    #[test]
    fn name_path_preserves_spelling_and_applies_profile_key(
        comps in prop::collection::vec(arb_component(), 1..5),
    ) {
        // Empty path rejected under both profiles.
        prop_assert!(matches!(
            NamePath::new(Vec::<String>::new(), ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new(Vec::<String>::new(), ComparisonProfile::NfkcCaseFold),
            Err(NameCandidateError::Invalid(_))
        ));

        let exact = NamePath::new(comps.clone(), ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("exact NamePath failed: {err}")))?;
        let folded = NamePath::new(comps.clone(), ComparisonProfile::NfkcCaseFold)
            .map_err(|err| TestCaseError::fail(format!("folded NamePath failed: {err}")))?;

        // Original spelling is never rewritten.
        prop_assert_eq!(exact.components(), comps.as_slice());
        prop_assert_eq!(folded.components(), comps.as_slice());
        prop_assert_eq!(exact.comparison_key(), comps.clone());

        // Upper-cased ASCII variant produces the same NfkcCaseFold comparison key.
        let upper_comps: Vec<String> = comps.iter().map(|c| c.to_ascii_uppercase()).collect();
        let upper_folded = NamePath::new(upper_comps, ComparisonProfile::NfkcCaseFold)
            .map_err(|err| TestCaseError::fail(format!("upper folded NamePath failed: {err}")))?;
        prop_assert_eq!(folded.comparison_key(), upper_folded.comparison_key());
    }

    #[test]
    fn candidate_sign_verify_determinism_and_label_bounds(
        comps in prop::collection::vec(arb_component(), 1..4),
        target in prop::collection::vec(any::<u8>(), 0..64),
        source in arb_label(),
        scope in arb_label(),
        freshness in any::<u64>(),
        key_seed in any::<[u8; 32]>(),
        extra in 1_usize..24,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let path = NamePath::new(comps, ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath failed: {err}")))?;

        let c1 = NameCandidate::sign(path.clone(), target.clone(), &source, &scope, freshness, &key)
            .map_err(|err| TestCaseError::fail(format!("sign c1 failed: {err}")))?;
        let c2 = NameCandidate::sign(path.clone(), target.clone(), &source, &scope, freshness, &key)
            .map_err(|err| TestCaseError::fail(format!("sign c2 failed: {err}")))?;

        prop_assert!(c1.verify().is_ok());
        prop_assert_eq!(c1.target(), target.as_slice());
        prop_assert_eq!(c1.source(), source.as_str());
        prop_assert_eq!(c1.scope(), scope.as_str());
        prop_assert_eq!(c1.signer(), &key.verifying_key().to_bytes());

        let b1 = c1.canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes 1 failed: {err}")))?;
        let b2 = c2.canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes 2 failed: {err}")))?;
        prop_assert_eq!(b1, b2);

        let id1 = c1.candidate_id()
            .map_err(|err| TestCaseError::fail(format!("candidate_id 1 failed: {err}")))?;
        let id2 = c2.candidate_id()
            .map_err(|err| TestCaseError::fail(format!("candidate_id 2 failed: {err}")))?;
        prop_assert_eq!(id1, id2);

        // Empty or oversized source/scope labels fail closed.
        let oversized = "x".repeat(MAX_LABEL_BYTES + extra);
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), "", &scope, freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), &source, "", freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), &oversized, &scope, freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path, target, &source, &oversized, freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn store_preserves_collisions_filters_signers_and_orders_deterministically(
        base_comp in "[a-z]{2,10}",
        target_a in prop::collection::vec(any::<u8>(), 1..32),
        target_b in prop::collection::vec(any::<u8>(), 1..32),
        target_unauth in prop::collection::vec(any::<u8>(), 1..32),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_unauth in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_unauth && seed_b != seed_unauth);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_unauth = SigningKey::from_bytes(&seed_unauth);

        let lower_path = NamePath::new([base_comp.clone()], ComparisonProfile::NfkcCaseFold)
            .map_err(|err| TestCaseError::fail(format!("lower path failed: {err}")))?;
        let upper_path = NamePath::new([base_comp.to_ascii_uppercase()], ComparisonProfile::NfkcCaseFold)
            .map_err(|err| TestCaseError::fail(format!("upper path failed: {err}")))?;

        let ca = NameCandidate::sign(lower_path.clone(), target_a, "src-a", "scope-1", 1, &key_a)
            .map_err(|err| TestCaseError::fail(format!("sign a failed: {err}")))?;
        let cb = NameCandidate::sign(upper_path, target_b, "src-b", "scope-1", 2, &key_b)
            .map_err(|err| TestCaseError::fail(format!("sign b failed: {err}")))?;
        let cu = NameCandidate::sign(lower_path.clone(), target_unauth, "src-u", "scope-1", 3, &key_unauth)
            .map_err(|err| TestCaseError::fail(format!("sign u failed: {err}")))?;

        let mut store_ab = NameCandidateStore::default();
        store_ab.insert(ca.clone())
            .map_err(|err| TestCaseError::fail(format!("insert ca failed: {err}")))?;
        store_ab.insert(cb.clone())
            .map_err(|err| TestCaseError::fail(format!("insert cb failed: {err}")))?;
        store_ab.insert(cu.clone())
            .map_err(|err| TestCaseError::fail(format!("insert cu failed: {err}")))?;

        let mut store_ba = NameCandidateStore::default();
        store_ba.insert(cu)
            .map_err(|err| TestCaseError::fail(format!("insert cu rev failed: {err}")))?;
        store_ba.insert(cb)
            .map_err(|err| TestCaseError::fail(format!("insert cb rev failed: {err}")))?;
        store_ba.insert(ca)
            .map_err(|err| TestCaseError::fail(format!("insert ca rev failed: {err}")))?;

        let mut authorized = BTreeSet::new();
        authorized.insert(key_a.verifying_key().to_bytes());
        authorized.insert(key_b.verifying_key().to_bytes());

        let res_ab = store_ab.query(&lower_path, &authorized)
            .map_err(|err| TestCaseError::fail(format!("query ab failed: {err}")))?;
        let res_ba = store_ba.query(&lower_path, &authorized)
            .map_err(|err| TestCaseError::fail(format!("query ba failed: {err}")))?;

        // Both colliding authorized candidates are preserved; unauthorized candidate is excluded.
        prop_assert_eq!(res_ab.len(), 2);
        // Insertion order does not affect output ordering.
        prop_assert_eq!(res_ab, res_ba);
    }
}
