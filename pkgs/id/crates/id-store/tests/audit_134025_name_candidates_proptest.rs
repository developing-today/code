#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::name_candidates` (audit batch 2026-12-26T13:40:25Z).
//!
//! Covers:
//! - Spelling preservation and NFKC/case-fold idempotency in `NamePath`
//! - Label validation, deterministic canonical encoding, and signature verification in `NameCandidate`
//! - Collision preservation, authorization filtering, and deterministic identity ordering in `NameCandidateStore`

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use proptest::prelude::*;

fn safe_component_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_.-]{1,24}"
}

fn safe_label_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_.:/-]{1,32}"
}

fn profile_strategy() -> impl Strategy<Value = ComparisonProfile> {
    prop_oneof![
        Just(ComparisonProfile::Exact),
        Just(ComparisonProfile::NfkcCaseFold),
    ]
}

proptest! {
    #[test]
    fn name_path_preserves_spelling_and_nfkc_key_is_idempotent(
        components in prop::collection::vec(safe_component_strategy(), 1..=5),
        profile in profile_strategy(),
    ) {
        let path = NamePath::new(components.clone(), profile).unwrap();
        prop_assert_eq!(path.components(), components.as_slice());
        prop_assert_eq!(path.profile(), profile);

        let key = path.comparison_key();
        prop_assert_eq!(key.len(), components.len());

        match profile {
            ComparisonProfile::Exact => prop_assert_eq!(key, components),
            ComparisonProfile::NfkcCaseFold => {
                let reparsed = NamePath::new(key.clone(), ComparisonProfile::NfkcCaseFold).unwrap();
                prop_assert_eq!(reparsed.comparison_key(), key);
            }
        }
    }

    #[test]
    fn name_path_rejects_empty_or_control_components(
        prefix in "[A-Za-z0-9]{0,8}",
        ctrl in 0u8..0x20u8,
        suffix in "[A-Za-z0-9]{0,8}",
        profile in profile_strategy(),
    ) {
        let empty_path = NamePath::new(Vec::<String>::new(), profile);
        prop_assert!(matches!(empty_path, Err(NameCandidateError::Invalid(_))));

        let empty_comp = NamePath::new(vec![String::new()], profile);
        prop_assert!(matches!(empty_comp, Err(NameCandidateError::Invalid(_))));

        let mut bad = prefix;
        bad.push(ctrl as char);
        bad.push_str(&suffix);
        let ctrl_path = NamePath::new(vec![bad], profile);
        prop_assert!(matches!(ctrl_path, Err(NameCandidateError::Invalid(_))));
    }

    #[test]
    fn signed_candidate_verifies_and_has_deterministic_id(
        components in prop::collection::vec(safe_component_strategy(), 1..=4),
        profile in profile_strategy(),
        target in prop::collection::vec(any::<u8>(), 0..=64),
        source in safe_label_strategy(),
        scope in safe_label_strategy(),
        freshness in any::<u64>(),
        seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let path = NamePath::new(components, profile).unwrap();
        let cand = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key,
        )
        .unwrap();

        prop_assert!(cand.verify().is_ok());
        prop_assert_eq!(cand.name(), &path);
        prop_assert_eq!(cand.target(), target.as_slice());
        prop_assert_eq!(cand.source(), source.as_str());
        prop_assert_eq!(cand.scope(), scope.as_str());
        prop_assert_eq!(cand.signer(), &key.verifying_key().to_bytes());

        let bytes_a = cand.canonical_bytes().unwrap();
        let bytes_b = cand.canonical_bytes().unwrap();
        prop_assert_eq!(bytes_a, bytes_b);

        let id_a = cand.candidate_id().unwrap();
        let id_b = cand.candidate_id().unwrap();
        prop_assert_eq!(id_a, id_b);
    }

    #[test]
    fn candidate_sign_rejects_empty_or_overlong_labels(
        comp in safe_component_strategy(),
        extra in 1usize..=32,
        seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let path = NamePath::new(vec![comp], ComparisonProfile::Exact).unwrap();
        let overlong = "a".repeat(MAX_LABEL_BYTES + extra);

        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), vec![1], "", "scope", 1, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), vec![1], "source", "", 1, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), vec![1], overlong.clone(), "scope", 1, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path, vec![1], "source", overlong, 1, &key),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn store_preserves_collisions_and_orders_deterministically(
        comp in "[a-z]{1,12}",
        target_a in prop::collection::vec(any::<u8>(), 1..=16),
        target_b in prop::collection::vec(any::<u8>(), 1..=16),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_unauth in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_unauth && seed_b != seed_unauth);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_unauth = SigningKey::from_bytes(&seed_unauth);

        let lower = NamePath::new(vec![comp.clone()], ComparisonProfile::NfkcCaseFold).unwrap();
        let upper = NamePath::new(vec![comp.to_uppercase()], ComparisonProfile::NfkcCaseFold).unwrap();

        let cand_a = NameCandidate::sign(lower.clone(), target_a, "src-a", "ns", 1, &key_a).unwrap();
        let cand_b = NameCandidate::sign(upper, target_b, "src-b", "ns", 2, &key_b).unwrap();
        let cand_unauth =
            NameCandidate::sign(lower.clone(), vec![9], "src-u", "ns", 3, &key_unauth).unwrap();

        let mut store_ab = NameCandidateStore::default();
        store_ab.insert(cand_a.clone()).unwrap();
        store_ab.insert(cand_b.clone()).unwrap();
        store_ab.insert(cand_unauth.clone()).unwrap();

        let mut store_ba = NameCandidateStore::default();
        store_ba.insert(cand_b).unwrap();
        store_ba.insert(cand_unauth).unwrap();
        store_ba.insert(cand_a).unwrap();

        let mut authorized = BTreeSet::new();
        authorized.insert(key_a.verifying_key().to_bytes());
        authorized.insert(key_b.verifying_key().to_bytes());

        let res_ab = store_ab.query(&lower, &authorized).unwrap();
        let res_ba = store_ba.query(&lower, &authorized).unwrap();

        prop_assert_eq!(res_ab.len(), 2);
        prop_assert_eq!(res_ab, res_ba);
    }
}
