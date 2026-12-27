//! Property-based tests for `id_store::name_candidates` paths, signatures, and collision-preserving store.
//!
//! Run `205002` (`Gemini` generic runtime, `2026-12-26T20:50:02Z` / `2026-12-26T14:50:02-06:00`).
//! Audits `pkgs/id/crates/id-store/src/name_candidates.rs` (`Refs #4405, #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = ComparisonProfile> {
    prop_oneof![
        Just(ComparisonProfile::Exact),
        Just(ComparisonProfile::NfkcCaseFold),
    ]
}

fn arb_component() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._-]{1,24}"
}

fn arb_components() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(arb_component(), 1..=4)
}

fn arb_label() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._:/-]{1,32}"
}

proptest! {
    #[test]
    fn name_path_preserves_spelling_and_nfkc_case_fold_is_idempotent(
        components in arb_components(),
        profile in arb_profile(),
    ) {
        let path = NamePath::new(components.clone(), profile).expect("valid NamePath");
        prop_assert_eq!(path.components(), components.as_slice());
        prop_assert_eq!(path.profile(), profile);

        let key = path.comparison_key();
        match profile {
            ComparisonProfile::Exact => prop_assert_eq!(key, components),
            ComparisonProfile::NfkcCaseFold => {
                let refolded = NamePath::new(key.clone(), ComparisonProfile::NfkcCaseFold)
                    .expect("folded key must remain valid NamePath")
                    .comparison_key();
                prop_assert_eq!(refolded, key);
            }
        }
    }

    #[test]
    fn name_path_rejects_empty_or_control_components(
        prefix in "[a-z]{1,6}",
        ctrl in prop_oneof![Just('\0'), Just('\n'), Just('\r'), Just('\x1b')],
    ) {
        prop_assert!(matches!(
            NamePath::new(Vec::<String>::new(), ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new([""], ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        let bad = format!("{prefix}{ctrl}x");
        prop_assert!(matches!(
            NamePath::new([bad], ComparisonProfile::NfkcCaseFold),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn candidate_sign_verify_and_id_determinism(
        components in arb_components(),
        profile in arb_profile(),
        target in prop::collection::vec(any::<u8>(), 0..=48),
        source in arb_label(),
        scope in arb_label(),
        freshness in any::<u64>(),
        seed in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let path = NamePath::new(components, profile).expect("valid NamePath");
        let c1 = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key,
        )
        .expect("sign succeeds");
        let c2 = NameCandidate::sign(path, target.clone(), source, scope, freshness, &key)
            .expect("second sign succeeds");

        prop_assert_eq!(c1.verify(), Ok(()));
        prop_assert_eq!(c1.signer(), &key.verifying_key().to_bytes());
        prop_assert_eq!(c1.target(), target.as_slice());
        prop_assert_eq!(
            c1.canonical_bytes().expect("canonical_bytes"),
            c2.canonical_bytes().expect("canonical_bytes")
        );
        prop_assert_eq!(
            c1.candidate_id().expect("candidate_id"),
            c2.candidate_id().expect("candidate_id")
        );
    }

    #[test]
    fn store_preserves_collisions_filters_signers_and_orders_deterministically(
        components in arb_components(),
        target_a in prop::collection::vec(any::<u8>(), 1..=24),
        target_b in prop::collection::vec(any::<u8>(), 1..=24),
        seed_a in 1u8..=100u8,
        seed_b in 101u8..=200u8,
    ) {
        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);
        let path = NamePath::new(components.clone(), ComparisonProfile::NfkcCaseFold)
            .expect("valid NamePath");

        let cand_a = NameCandidate::sign(
            path.clone(),
            target_a,
            "src-a",
            "scope-a",
            1,
            &key_a,
        )
        .expect("sign a");
        let cand_b = NameCandidate::sign(
            path.clone(),
            target_b,
            "src-b",
            "scope-b",
            2,
            &key_b,
        )
        .expect("sign b");

        // Order-independent query result across both insertion orders.
        let mut store_ab = NameCandidateStore::default();
        store_ab.insert(cand_a.clone()).expect("insert a");
        store_ab.insert(cand_b.clone()).expect("insert b");

        let mut store_ba = NameCandidateStore::default();
        store_ba.insert(cand_b.clone()).expect("insert b");
        store_ba.insert(cand_a.clone()).expect("insert a");

        let mut both = BTreeSet::new();
        both.insert(key_a.verifying_key().to_bytes());
        both.insert(key_b.verifying_key().to_bytes());

        let res_ab = store_ab.query(&path, &both).expect("query ab");
        let res_ba = store_ba.query(&path, &both).expect("query ba");
        prop_assert_eq!(res_ab.len(), 2);
        prop_assert_eq!(res_ab.clone(), res_ba);

        // Unauthorized signer is excluded.
        let mut only_a = BTreeSet::new();
        only_a.insert(key_a.verifying_key().to_bytes());
        let res_a = store_ab.query(&path, &only_a).expect("query only_a");
        prop_assert_eq!(res_a, vec![cand_a]);

        // Opposite comparison profile does not match.
        let exact_path = NamePath::new(components, ComparisonProfile::Exact).expect("valid Exact");
        let res_exact = store_ab.query(&exact_path, &both).expect("query exact");
        prop_assert!(res_exact.is_empty());
    }
}

#[test]
fn oversized_or_empty_labels_are_rejected_and_case_folding_handles_unicode() {
    let key = SigningKey::from_bytes(&[7; 32]);
    let path = NamePath::new(["Straße"], ComparisonProfile::NfkcCaseFold).expect("valid");
    assert_eq!(path.comparison_key(), vec!["strasse".to_owned()]);
    assert_eq!(path.components(), &["Straße".to_owned()]);

    let too_long = "a".repeat(MAX_LABEL_BYTES + 1);
    assert!(matches!(
        NameCandidate::sign(path.clone(), b"t".to_vec(), too_long, "scope", 1, &key),
        Err(NameCandidateError::Invalid(_))
    ));
    assert!(matches!(
        NameCandidate::sign(path, b"t".to_vec(), "src", "", 1, &key),
        Err(NameCandidateError::Invalid(_))
    ));
}
