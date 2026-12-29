#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::name_candidates` (run 083237, Refs #4405, #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use proptest::prelude::*;

fn arb_component() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._-]{1,20}"
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9._-]{0,31}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn name_path_preserves_spelling_and_enforces_validation(
        components in prop::collection::vec(arb_component(), 1..=5),
        ctrl in prop_oneof![Just('\n'), Just('\r'), Just('\t'), Just('\0')],
    ) {
        let exact = NamePath::new(components.clone(), ComparisonProfile::Exact).unwrap();
        prop_assert_eq!(exact.components(), components.as_slice());
        prop_assert_eq!(exact.profile(), ComparisonProfile::Exact);
        prop_assert_eq!(exact.comparison_key(), components);

        let folded = NamePath::new(exact.components().to_vec(), ComparisonProfile::NfkcCaseFold).unwrap();
        prop_assert_eq!(folded.components(), exact.components());
        let expected_lower: Vec<String> = exact
            .components()
            .iter()
            .map(|c| c.to_ascii_lowercase())
            .collect();
        prop_assert_eq!(folded.comparison_key(), expected_lower);

        let empty_path: Vec<String> = Vec::new();
        prop_assert!(matches!(
            NamePath::new(empty_path, ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new([""], ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        let bad_comp = format!("ok{ctrl}bad");
        prop_assert!(matches!(
            NamePath::new([bad_comp], ComparisonProfile::NfkcCaseFold),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn name_candidate_sign_verify_and_label_bounds(
        secret in any::<[u8; 32]>(),
        components in prop::collection::vec(arb_component(), 1..=4),
        target in prop::collection::vec(any::<u8>(), 0..=48),
        source in arb_label(),
        scope in arb_label(),
        freshness in any::<u64>(),
        overlong_extra in 1usize..=32,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let path = NamePath::new(components, ComparisonProfile::Exact).unwrap();

        let candidate = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key,
        )
        .unwrap();

        prop_assert!(candidate.verify().is_ok());
        prop_assert_eq!(candidate.name(), &path);
        prop_assert_eq!(candidate.target(), target.as_slice());
        prop_assert_eq!(candidate.source(), source.as_str());
        prop_assert_eq!(candidate.scope(), scope.as_str());
        prop_assert_eq!(candidate.signer(), &key.verifying_key().to_bytes());

        let bytes_a = candidate.canonical_bytes().unwrap();
        let bytes_b = candidate.canonical_bytes().unwrap();
        prop_assert_eq!(bytes_a, bytes_b);
        prop_assert_eq!(
            candidate.candidate_id().unwrap(),
            candidate.candidate_id().unwrap()
        );

        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), "", scope.clone(), freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        let too_long = "a".repeat(MAX_LABEL_BYTES + overlong_extra);
        prop_assert!(matches!(
            NameCandidate::sign(path, target, source, too_long, freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn candidate_store_preserves_collisions_and_orders_deterministically(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        secret_unauth in any::<[u8; 32]>(),
        stem in "[a-z]{2,12}",
        target_a in prop::collection::vec(any::<u8>(), 1..=16),
        target_b in prop::collection::vec(any::<u8>(), 1..=16),
        freshness_a in any::<u64>(),
        freshness_b in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&secret_a);
        let key_b = SigningKey::from_bytes(&secret_b);
        let key_u = SigningKey::from_bytes(&secret_unauth);

        let lower_path = NamePath::new([stem.clone()], ComparisonProfile::NfkcCaseFold).unwrap();
        let upper_path = NamePath::new([stem.to_ascii_uppercase()], ComparisonProfile::NfkcCaseFold).unwrap();

        let cand_a = NameCandidate::sign(lower_path.clone(), target_a, "src-a", "scope-1", freshness_a, &key_a).unwrap();
        let cand_b = NameCandidate::sign(upper_path, target_b, "src-b", "scope-1", freshness_b, &key_b).unwrap();
        let cand_u = NameCandidate::sign(lower_path.clone(), vec![9u8], "src-u", "scope-1", 1, &key_u).unwrap();

        let mut store_ab = NameCandidateStore::default();
        store_ab.insert(cand_a.clone()).unwrap();
        store_ab.insert(cand_b.clone()).unwrap();
        store_ab.insert(cand_u.clone()).unwrap();

        let mut store_ba = NameCandidateStore::default();
        store_ba.insert(cand_u).unwrap();
        store_ba.insert(cand_b).unwrap();
        store_ba.insert(cand_a).unwrap();

        let mut authorized = BTreeSet::new();
        authorized.insert(key_a.verifying_key().to_bytes());
        authorized.insert(key_b.verifying_key().to_bytes());

        let res_ab = store_ab.query(&lower_path, &authorized).unwrap();
        let res_ba = store_ba.query(&lower_path, &authorized).unwrap();
        prop_assert_eq!(&res_ab, &res_ba);

        let expected_count = if authorized.contains(&key_u.verifying_key().to_bytes()) { 3 } else { 2 };
        prop_assert_eq!(res_ab.len(), expected_count);
    }
}
