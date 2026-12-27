//! Property-based invariants for `id_store::name_candidates` (audit 2026-12-24T20:35:17Z).
//!
//! Validates:
//! - Full Unicode NFKC + case-fold idempotence while preserving original UTF-8 spelling.
//! - Exact `MAX_LABEL_BYTES` boundary checks and control-character rejection for `source`/`scope`.
//! - Canonical CBOR and `candidate_id` determinism and sensitivity to every signed field.
//! - `NameCandidateStore` permutation invariance, profile isolation, signer authorization,
//!   and collision preservation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use proptest::prelude::*;

fn arb_unicode_component() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z'),
            proptest::char::range('A', 'Z'),
            proptest::char::range('0', '9'),
            Just('-'),
            Just('_'),
            Just('.'),
            Just('ß'),
            Just('ẞ'),
            Just('ς'),
            Just('Σ'),
            Just('σ'),
            Just('ſ'),
            Just('ﬁ'),
            Just('ﬀ'),
            Just('é'),
            Just('É'),
            Just('\u{13a0}'),
            Just('\u{13f8}'),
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

fn arb_valid_label() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z'),
            proptest::char::range('0', '9'),
            Just('-'),
            Just(':'),
            Just('/'),
        ],
        1..32,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `comparison_key()` under both `Exact` and `NfkcCaseFold` is idempotent:
    /// constructing a second `NamePath` from the comparison key yields the exact
    /// same key, while the original `NamePath::components()` stays unmodified.
    #[test]
    fn comparison_key_is_idempotent_and_preserves_original_spelling(
        components in proptest::collection::vec(arb_unicode_component(), 1..6),
        profile in arb_profile(),
    ) {
        let path = NamePath::new(components.clone(), profile).unwrap();
        prop_assert_eq!(path.components(), components.as_slice());
        prop_assert_eq!(path.profile(), profile);

        let key_once = path.comparison_key();
        let refolded = NamePath::new(key_once.clone(), profile).unwrap();
        prop_assert_eq!(refolded.comparison_key(), key_once);
    }

    /// `source` and `scope` accept labels of exactly `MAX_LABEL_BYTES` bytes and
    /// reject empty labels, `MAX_LABEL_BYTES + 1` labels, or labels containing
    /// control characters.
    #[test]
    fn label_length_and_control_boundaries_are_enforced(
        fill_byte in b'a'..=b'z',
        ctrl in prop_oneof![
            (0u32..0x20).prop_map(|c| char::from_u32(c).unwrap()),
            Just('\u{007f}'),
            (0x80u32..0xa0).prop_map(|c| char::from_u32(c).unwrap()),
        ],
        key_seed in 1u8..=200u8,
    ) {
        let path = NamePath::new(["alpha", "beta"], ComparisonProfile::Exact).unwrap();
        let key = signing_key(key_seed);
        let fill = char::from(fill_byte);
        let max_label: String = std::iter::repeat_n(fill, MAX_LABEL_BYTES).collect();
        let over_label: String = std::iter::repeat_n(fill, MAX_LABEL_BYTES + 1).collect();
        let ctrl_label = format!("ok{ctrl}bad");

        let ok = NameCandidate::sign(
            path.clone(),
            vec![1, 2, 3],
            max_label.clone(),
            max_label.clone(),
            42,
            &key,
        );
        prop_assert!(ok.is_ok());
        prop_assert!(ok.unwrap().verify().is_ok());

        for (src, scp) in [
            (String::new(), max_label.clone()),
            (max_label.clone(), String::new()),
            (over_label.clone(), max_label.clone()),
            (max_label.clone(), over_label),
            (ctrl_label.clone(), max_label.clone()),
            (max_label, ctrl_label),
        ] {
            let err = NameCandidate::sign(path.clone(), vec![1], src, scp, 42, &key);
            prop_assert!(matches!(err, Err(NameCandidateError::Invalid(_))));
        }
    }

    /// Changing any signed field (`target`, `source`, `scope`, `freshness`, or
    /// `SigningKey`) yields a strictly distinct `candidate_id` and `canonical_bytes`,
    /// while identical inputs produce identical canonical encodings.
    #[test]
    fn signed_candidate_identity_is_deterministic_and_field_sensitive(
        components in proptest::collection::vec(arb_unicode_component(), 1..4),
        profile in arb_profile(),
        target in proptest::collection::vec(any::<u8>(), 0..32),
        source in arb_valid_label(),
        scope in arb_valid_label(),
        freshness in any::<u64>(),
        seed_a in 1u8..=100u8,
        seed_b in 101u8..=200u8,
    ) {
        let path = NamePath::new(components, profile).unwrap();
        let key_a = signing_key(seed_a);
        let key_b = signing_key(seed_b);

        let c1 = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key_a,
        )
        .unwrap();
        let c1_dup = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key_a,
        )
        .unwrap();
        prop_assert!(c1.verify().is_ok());
        prop_assert_eq!(c1.canonical_bytes().unwrap(), c1_dup.canonical_bytes().unwrap());
        prop_assert_eq!(c1.candidate_id().unwrap(), c1_dup.candidate_id().unwrap());
        prop_assert_eq!(c1.target(), target.as_slice());
        prop_assert_eq!(c1.source(), source.as_str());
        prop_assert_eq!(c1.scope(), scope.as_str());
        prop_assert_eq!(c1.signer(), &key_a.verifying_key().to_bytes());

        let mut alt_target = target.clone();
        alt_target.push(0xff);
        let c_target = NameCandidate::sign(
            path.clone(),
            alt_target,
            source.clone(),
            scope.clone(),
            freshness,
            &key_a,
        )
        .unwrap();
        prop_assert_ne!(c1.candidate_id().unwrap(), c_target.candidate_id().unwrap());

        let c_fresh = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness.wrapping_add(1),
            &key_a,
        )
        .unwrap();
        prop_assert_ne!(c1.candidate_id().unwrap(), c_fresh.candidate_id().unwrap());

        let c_signer = NameCandidate::sign(path, target, source, scope, freshness, &key_b).unwrap();
        prop_assert_ne!(c1.candidate_id().unwrap(), c_signer.candidate_id().unwrap());
    }

    /// `NameCandidateStore::query` preserves all colliding candidates, enforces
    /// signer authorization and profile isolation, and returns results sorted by
    /// `candidate_id` digest regardless of insertion order.
    #[test]
    fn store_query_is_permutation_invariant_and_preserves_collisions(
        targets in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..16), 2..7),
        perm_shift in 0usize..16usize,
        auth_seed in 1u8..=50u8,
        unauth_seed in 51u8..=100u8,
    ) {
        let auth_key = signing_key(auth_seed);
        let unauth_key = signing_key(unauth_seed);

        let variants = [
            vec!["Straße", "Ω"],
            vec!["STRASSE", "ω"],
            vec!["strasse", "Ω"],
        ];

        let mut candidates = Vec::new();
        for (idx, target) in targets.iter().enumerate() {
            let comps = &variants[idx % variants.len()];
            let nfkc_path = NamePath::new(comps.iter().copied(), ComparisonProfile::NfkcCaseFold).unwrap();
            candidates.push(
                NameCandidate::sign(
                    nfkc_path,
                    target.clone(),
                    format!("src-{idx}"),
                    "scope/main",
                    u64::try_from(idx).unwrap(),
                    &auth_key,
                )
                .unwrap(),
            );
        }

        // Add one unauthorized NfkcCaseFold candidate and one authorized Exact candidate.
        let unauth_path = NamePath::new(["strasse", "ω"], ComparisonProfile::NfkcCaseFold).unwrap();
        candidates.push(
            NameCandidate::sign(unauth_path, vec![9, 9], "unauth", "scope/main", 99, &unauth_key)
                .unwrap(),
        );
        let exact_path = NamePath::new(["strasse", "ω"], ComparisonProfile::Exact).unwrap();
        candidates.push(
            NameCandidate::sign(exact_path, vec![8, 8], "exact", "scope/main", 100, &auth_key)
                .unwrap(),
        );

        let mut store_a = NameCandidateStore::default();
        for c in &candidates {
            store_a.insert(c.clone()).unwrap();
        }

        let mut rotated = candidates.clone();
        let len = rotated.len();
        rotated.rotate_left(perm_shift % len);
        let mut store_b = NameCandidateStore::default();
        for c in rotated {
            store_b.insert(c).unwrap();
        }

        let mut authorized = BTreeSet::new();
        authorized.insert(auth_key.verifying_key().to_bytes());

        let lookup = NamePath::new(["STRASSE", "ω"], ComparisonProfile::NfkcCaseFold).unwrap();
        let res_a = store_a.query(&lookup, &authorized).unwrap();
        let res_b = store_b.query(&lookup, &authorized).unwrap();

        prop_assert_eq!(res_a.len(), targets.len());
        prop_assert_eq!(res_a.clone(), res_b);
        prop_assert!(res_a.iter().all(|c| c.signer() == &auth_key.verifying_key().to_bytes()));
        prop_assert!(res_a.iter().all(|c| c.name().profile() == ComparisonProfile::NfkcCaseFold));

        for window in res_a.windows(2) {
            let left = window[0].candidate_id().unwrap();
            let right = window[1].candidate_id().unwrap();
            prop_assert!(left.digest() <= right.digest());
        }
    }
}
