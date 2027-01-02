#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::name_candidates` (run 064345).
//!
//! Covers:
//! - `NamePath` spelling preservation, control-char/empty rejection, and `NfkcCaseFold` equivalence
//! - `NameCandidate::sign` label boundaries (`1..=MAX_LABEL_BYTES`), verification, and canonical/ID determinism
//! - `NameCandidateStore` collision preservation, signer allowlist filtering, profile isolation, and deterministic `candidate_id` sort order

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NAME_CANDIDATE_DOMAIN, NameCandidate, NameCandidateError,
    NameCandidateStore, NamePath, RECORD_VERSION,
};
use proptest::prelude::*;

fn visible_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,20}"
}

proptest! {
    #[test]
    fn name_path_preserves_spelling_and_enforces_validation_and_folding(
        parts in prop::collection::vec(visible_segment(), 1..=5),
    ) {
        prop_assert_eq!(NAME_CANDIDATE_DOMAIN, "id.name-candidate/v1");
        prop_assert_eq!(RECORD_VERSION, 1);

        let exact = NamePath::new(parts.clone(), ComparisonProfile::Exact).unwrap();
        prop_assert_eq!(exact.components(), parts.as_slice());
        prop_assert_eq!(exact.profile(), ComparisonProfile::Exact);
        prop_assert_eq!(exact.comparison_key(), parts.clone());

        let upper: Vec<String> = parts.iter().map(|s| s.to_uppercase()).collect();
        let lower: Vec<String> = parts.iter().map(|s| s.to_lowercase()).collect();
        let folded_upper = NamePath::new(upper.clone(), ComparisonProfile::NfkcCaseFold).unwrap();
        let folded_lower = NamePath::new(lower, ComparisonProfile::NfkcCaseFold).unwrap();
        // Original spelling untouched even under NfkcCaseFold.
        prop_assert_eq!(folded_upper.components(), upper.as_slice());
        prop_assert_eq!(folded_upper.comparison_key(), folded_lower.comparison_key());

        // Empty path, empty component, and control chars rejected.
        prop_assert!(matches!(
            NamePath::new(Vec::<String>::new(), ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new(vec![""], ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new(vec!["bad\ncomp"], ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn signed_candidate_validates_label_bounds_and_is_canonical(
        source_len in 1usize..=MAX_LABEL_BYTES,
        scope_len in 1usize..=MAX_LABEL_BYTES,
        excess in 1usize..=32,
        target in prop::collection::vec(any::<u8>(), 0..=64),
        freshness in any::<u64>(),
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let path = NamePath::new(vec!["org", "app"], ComparisonProfile::Exact).unwrap();
        let source = "s".repeat(source_len);
        let scope = "c".repeat(scope_len);

        let cand = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key,
        )
        .unwrap();
        cand.verify().unwrap();
        prop_assert_eq!(cand.source(), source.as_str());
        prop_assert_eq!(cand.scope(), scope.as_str());
        prop_assert_eq!(cand.target(), target.as_slice());
        prop_assert_eq!(cand.signer(), &key.verifying_key().to_bytes());
        prop_assert_eq!(cand.canonical_bytes().unwrap(), cand.canonical_bytes().unwrap());
        prop_assert_eq!(cand.candidate_id().unwrap(), cand.candidate_id().unwrap());

        // Invalid source/scope labels rejected.
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), vec![1], "", "ok", 1, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(
                path.clone(),
                vec![1],
                "x".repeat(MAX_LABEL_BYTES + excess),
                "ok",
                1,
                &key
            ),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path, vec![1], "ok", "bad\0scope", 1, &key),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn candidate_store_preserves_collisions_filters_signers_and_sorts_deterministically(
        targets in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 2..=8),
        signer_a_seed in 1u8..50,
        signer_b_seed in 51u8..100,
    ) {
        let key_a = SigningKey::from_bytes(&[signer_a_seed; 32]);
        let key_b = SigningKey::from_bytes(&[signer_b_seed; 32]);
        let mut store = NameCandidateStore::default();

        // Insert colliding candidates under NfkcCaseFold using mixed spellings ("Straße" vs "STRASSE").
        for (idx, target) in targets.iter().enumerate() {
            let spelling = if idx % 2 == 0 { "Straße" } else { "STRASSE" };
            let path = NamePath::new(vec![spelling], ComparisonProfile::NfkcCaseFold).unwrap();
            let signer = if idx % 2 == 0 { &key_a } else { &key_b };
            let cand = NameCandidate::sign(
                path,
                target.clone(),
                "src",
                "ns",
                u64::try_from(idx).unwrap(),
                signer,
            )
            .unwrap();
            store.insert(cand).unwrap();
        }

        // Also insert an Exact-profile candidate that must not match an NfkcCaseFold query.
        let exact_cand = NameCandidate::sign(
            NamePath::new(vec!["strasse"], ComparisonProfile::Exact).unwrap(),
            vec![0xFF],
            "src",
            "ns",
            999,
            &key_a,
        )
        .unwrap();
        store.insert(exact_cand).unwrap();

        let query_path = NamePath::new(vec!["strasse"], ComparisonProfile::NfkcCaseFold).unwrap();
        let mut both = BTreeSet::new();
        both.insert(key_a.verifying_key().to_bytes());
        both.insert(key_b.verifying_key().to_bytes());

        let hits = store.query(&query_path, &both).unwrap();
        prop_assert_eq!(hits.len(), targets.len());
        for pair in hits.windows(2) {
            let d0 = *pair[0].candidate_id().unwrap().digest();
            let d1 = *pair[1].candidate_id().unwrap().digest();
            prop_assert!(d0 <= d1);
        }

        // Restricting authorized_signers to key_a returns only key_a's candidates.
        let mut only_a = BTreeSet::new();
        only_a.insert(key_a.verifying_key().to_bytes());
        let a_hits = store.query(&query_path, &only_a).unwrap();
        prop_assert_eq!(a_hits.len(), targets.len().div_ceil(2));
        for c in &a_hits {
            prop_assert_eq!(c.signer(), &key_a.verifying_key().to_bytes());
        }
    }
}
