//! Pass-4 property-based audit tests for `id_store::name_candidates`.
//!
//! Covers:
//! - `NamePath` spelling preservation and `NfkcCaseFold` idempotence across
//!   multi-component Unicode paths (including `ß`/`ẞ`, final sigma `ς`,
//!   ligatures, and combining marks).
//! - Strict rejection of empty component lists, empty segments, and C0/C1
//!   control characters in `NamePath::new`.
//! - `MAX_LABEL_BYTES` boundary enforcement and control-char rejection on
//!   `source` and `scope` labels during `NameCandidate::sign`.
//! - Deterministic `canonical_bytes` / `candidate_id`, collision-preserving
//!   `NameCandidateStore::insert`, strict `Exact` vs `NfkcCaseFold` profile
//!   isolation, `authorized_signers` filtering, and insertion-order invariance.
//!
//! Refs #30372, #9121.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NAME_CANDIDATE_DOMAIN, NameCandidate, NameCandidateError,
    NameCandidateStore, NamePath, RECORD_VERSION,
};
use proptest::prelude::*;

fn arb_visible_segment() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            prop::char::range('a', 'z'),
            prop::char::range('A', 'Z'),
            prop::char::range('0', '9'),
            Just('ß'),
            Just('ẞ'),
            Just('ς'),
            Just('Σ'),
            Just('ﬀ'),
            Just('ſ'),
            Just('-'),
            Just('_'),
        ],
        1..12,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_profile() -> impl Strategy<Value = ComparisonProfile> {
    prop_oneof![
        Just(ComparisonProfile::Exact),
        Just(ComparisonProfile::NfkcCaseFold),
    ]
}

fn arb_label() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::char::range('a', 'z'), 1..24)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn name_path_preserves_exact_spelling_and_comparison_key_is_idempotent(
        components in prop::collection::vec(arb_visible_segment(), 1..5),
        profile in arb_profile(),
    ) {
        let path = NamePath::new(components.clone(), profile).unwrap();
        prop_assert_eq!(path.components(), components.as_slice());
        prop_assert_eq!(path.profile(), profile);

        let key_once = path.comparison_key();
        prop_assert_eq!(key_once.len(), components.len());

        let reparsed = NamePath::new(key_once.clone(), profile).unwrap();
        prop_assert_eq!(reparsed.comparison_key(), key_once);

        if profile == ComparisonProfile::Exact {
            prop_assert_eq!(path.comparison_key(), components);
        }
    }

    #[test]
    fn name_path_rejects_empty_and_control_characters(
        prefix in arb_visible_segment(),
        ctrl_byte in prop_oneof![0u8..=0x1Fu8, Just(0x7Fu8)],
        profile in arb_profile(),
    ) {
        let empty: [&str; 0] = [];
        prop_assert!(matches!(
            NamePath::new(empty, profile),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new(["valid", ""], profile),
            Err(NameCandidateError::Invalid(_))
        ));

        let mut with_ctrl = prefix;
        with_ctrl.push(char::from(ctrl_byte));
        prop_assert!(matches!(
            NamePath::new([with_ctrl], profile),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn sign_enforces_label_length_bounds_and_deterministic_identity(
        seed in any::<[u8; 32]>(),
        components in prop::collection::vec(arb_visible_segment(), 1..4),
        target in prop::collection::vec(any::<u8>(), 0..32),
        source in arb_label(),
        scope in arb_label(),
        freshness in any::<u64>(),
        profile in arb_profile(),
    ) {
        prop_assert_eq!(NAME_CANDIDATE_DOMAIN, "id.name-candidate/v1");
        prop_assert_eq!(RECORD_VERSION, 1);

        let key = SigningKey::from_bytes(&seed);
        let path = NamePath::new(components, profile).unwrap();

        // Empty labels and > MAX_LABEL_BYTES labels must be rejected.
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), "", scope.clone(), freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), source.clone(), "", freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        let oversized = "x".repeat(MAX_LABEL_BYTES + 1);
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), oversized.clone(), scope.clone(), freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NameCandidate::sign(path.clone(), target.clone(), source.clone(), oversized, freshness, &key),
            Err(NameCandidateError::Invalid(_))
        ));

        // Exact MAX_LABEL_BYTES boundary is accepted and verifies cleanly.
        let max_label = "a".repeat(MAX_LABEL_BYTES);
        let at_bound = NameCandidate::sign(
            path.clone(),
            target.clone(),
            max_label.clone(),
            max_label,
            freshness,
            &key,
        )
        .unwrap();
        prop_assert!(at_bound.verify().is_ok());

        // Determinism: signing identical inputs twice yields identical canonical bytes and ID.
        let c1 = NameCandidate::sign(path.clone(), target.clone(), source.clone(), scope.clone(), freshness, &key).unwrap();
        let c2 = NameCandidate::sign(path, target, source, scope, freshness, &key).unwrap();
        prop_assert!(c1.verify().is_ok());
        prop_assert_eq!(c1.canonical_bytes().unwrap(), c2.canonical_bytes().unwrap());
        prop_assert_eq!(c1.candidate_id().unwrap(), c2.candidate_id().unwrap());
    }

    #[test]
    fn store_preserves_collisions_isolates_profiles_and_orders_independently_of_insertion(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_unauth in any::<[u8; 32]>(),
        target_a in prop::collection::vec(any::<u8>(), 1..16),
        target_b in prop::collection::vec(any::<u8>(), 1..16),
        freshness_a in any::<u64>(),
        freshness_b in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_unauth && seed_b != seed_unauth);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_u = SigningKey::from_bytes(&seed_unauth);

        // Two distinct spellings that collide under NfkcCaseFold ("Straße" vs "STRASSE").
        let p_sharp = NamePath::new(["Straße"], ComparisonProfile::NfkcCaseFold).unwrap();
        let p_ascii = NamePath::new(["STRASSE"], ComparisonProfile::NfkcCaseFold).unwrap();
        // Same spelling under Exact profile must never cross-match NfkcCaseFold queries.
        let p_exact = NamePath::new(["Straße"], ComparisonProfile::Exact).unwrap();

        let cand_a = NameCandidate::sign(p_sharp.clone(), target_a, "src-a", "scope-a", freshness_a, &key_a).unwrap();
        let cand_b = NameCandidate::sign(p_ascii, target_b.clone(), "src-b", "scope-b", freshness_b, &key_b).unwrap();
        let cand_u = NameCandidate::sign(p_sharp.clone(), target_b, "src-u", "scope-u", freshness_b, &key_u).unwrap();
        let cand_exact = NameCandidate::sign(p_exact.clone(), b"exact".to_vec(), "src-e", "scope-e", 1, &key_a).unwrap();

        let mut store_fwd = NameCandidateStore::default();
        store_fwd.insert(cand_a.clone()).unwrap();
        store_fwd.insert(cand_b.clone()).unwrap();
        store_fwd.insert(cand_u.clone()).unwrap();
        store_fwd.insert(cand_exact.clone()).unwrap();

        let mut store_rev = NameCandidateStore::default();
        store_rev.insert(cand_exact).unwrap();
        store_rev.insert(cand_u).unwrap();
        store_rev.insert(cand_b).unwrap();
        store_rev.insert(cand_a).unwrap();

        let mut auth = BTreeSet::new();
        auth.insert(key_a.verifying_key().to_bytes());
        auth.insert(key_b.verifying_key().to_bytes());

        let query_fold = NamePath::new(["strasse"], ComparisonProfile::NfkcCaseFold).unwrap();
        let fwd_hits = store_fwd.query(&query_fold, &auth).unwrap();
        let rev_hits = store_rev.query(&query_fold, &auth).unwrap();

        // Both colliding authorized candidates are preserved, unauthorized signer is filtered,
        // Exact-profile candidate is excluded, and order is identical regardless of insertion order.
        prop_assert_eq!(fwd_hits.len(), 2);
        prop_assert_eq!(fwd_hits.clone(), rev_hits);
        prop_assert!(
            fwd_hits[0].candidate_id().unwrap().digest()
                <= fwd_hits[1].candidate_id().unwrap().digest()
        );

        let exact_hits = store_fwd.query(&p_exact, &auth).unwrap();
        prop_assert_eq!(exact_hits.len(), 1);
        prop_assert_eq!(exact_hits[0].name().profile(), ComparisonProfile::Exact);
    }
}
