//! Property-based invariants for [`id_store::name_candidates`].
//!
//! Validates `NamePath` spelling preservation and control-char rejection,
//! `MAX_LABEL_BYTES` boundary checks, deterministic `candidate_id` /
//! `canonical_bytes`, and `NameCandidateStore` permutation invariance and
//! collision preservation across signers and comparison profiles.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

fn arb_visible_component() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z'),
            proptest::char::range('A', 'Z'),
            proptest::char::range('0', '9'),
            Just('-'),
            Just('_'),
            Just(' '),
            Just('é'),
            Just('É'),
            Just('Ｄ'),
            Just('ﬁ'),
            Just('ß'),
            Just('ẞ'),
            Just('ς'),
            Just('Σ'),
            Just('ſ'),
        ],
        1..12,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_profile() -> impl Strategy<Value = ComparisonProfile> {
    prop_oneof![
        Just(ComparisonProfile::Exact),
        Just(ComparisonProfile::NfkcCaseFold)
    ]
}

fn arb_label() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 1..24)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `NamePath::new` preserves original component spelling verbatim under both
    /// profiles, and `comparison_key()` matches NFKC + full Unicode case
    /// folding under `NfkcCaseFold` while remaining exact under `Exact`. The
    /// oracle below spells the fold out for the generated alphabet only
    /// (ß/ẞ -> ss, final sigma -> sigma, long s -> s, lowercase otherwise),
    /// so it stays independent of the implementation's fold table (#30372).
    #[test]
    fn name_path_preserves_spelling_and_computes_expected_comparison_key(
        components in proptest::collection::vec(arb_visible_component(), 1..6),
        profile in arb_profile(),
    ) {
        let path = NamePath::new(components.clone(), profile).unwrap();
        prop_assert_eq!(path.components(), components.as_slice());
        prop_assert_eq!(path.profile(), profile);

        let expected_key: Vec<String> = components
            .iter()
            .map(|c| match profile {
                ComparisonProfile::Exact => c.clone(),
                ComparisonProfile::NfkcCaseFold => c
                    .nfkc()
                    .flat_map(|ch| match ch {
                        'ß' | 'ẞ' => "ss".chars().collect::<Vec<_>>(),
                        'ς' => vec!['σ'],
                        'ſ' => vec!['s'],
                        other => other.to_lowercase().collect(),
                    })
                    .collect(),
            })
            .collect();
        prop_assert_eq!(path.comparison_key(), expected_key);
    }

    /// `NamePath::new` rejects empty paths, empty components, and any component
    /// carrying an ASCII or C1 control character.
    #[test]
    fn name_path_rejects_empty_and_control_characters(
        prefix in proptest::collection::vec(proptest::char::range('a', 'z'), 0..6),
        ctrl in prop_oneof![
            (0u32..0x20).prop_map(|c| char::from_u32(c).unwrap()),
            Just('\u{007f}'),
            (0x80u32..0xa0).prop_map(|c| char::from_u32(c).unwrap()),
        ],
        suffix in proptest::collection::vec(proptest::char::range('a', 'z'), 0..6),
        profile in arb_profile(),
    ) {
        prop_assert!(matches!(
            NamePath::new(Vec::<String>::new(), profile),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new([""], profile),
            Err(NameCandidateError::Invalid(_))
        ));

        let mut bad = prefix.into_iter().collect::<String>();
        bad.push(ctrl);
        bad.extend(suffix);
        prop_assert!(matches!(
            NamePath::new([bad], profile),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    /// `NameCandidate::sign` enforces `MAX_LABEL_BYTES` (256) and non-empty
    /// visible-char constraints on both `source` and `scope`.
    #[test]
    fn sign_enforces_source_and_scope_label_boundaries(
        seed in any::<u8>(),
        fill_char in prop_oneof![Just('a'), Just('Z'), Just('0'), Just('-')],
        target in proptest::collection::vec(any::<u8>(), 0..32),
        freshness in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let path = NamePath::new(["root", "item"], ComparisonProfile::Exact).unwrap();
        let exact_max: String = std::iter::repeat_n(fill_char, MAX_LABEL_BYTES).collect();
        let over_max: String = std::iter::repeat_n(fill_char, MAX_LABEL_BYTES + 1).collect();

        // Exact boundary succeeds and verifies.
        let ok = NameCandidate::sign(
            path.clone(),
            target.clone(),
            exact_max.clone(),
            exact_max.clone(),
            freshness,
            &key,
        )
        .unwrap();
        prop_assert!(ok.verify().is_ok());
        prop_assert_eq!(ok.source(), exact_max.as_str());
        prop_assert_eq!(ok.scope(), exact_max.as_str());
        prop_assert_eq!(ok.target(), target.as_slice());

        // Empty or oversize source/scope rejected.
        for (src, scp) in [
            ("", "ok"),
            ("ok", ""),
            (over_max.as_str(), "ok"),
            ("ok", over_max.as_str()),
            ("bad\nlabel", "ok"),
            ("ok", "bad\tlabel"),
        ] {
            prop_assert!(matches!(
                NameCandidate::sign(path.clone(), target.clone(), src, scp, freshness, &key),
                Err(NameCandidateError::Invalid(_))
            ));
        }
    }

    /// `canonical_bytes` and `candidate_id` are deterministic for a signed
    /// candidate, and distinct freshness values produce distinct IDs.
    #[test]
    fn candidate_id_and_canonical_bytes_are_deterministic_and_sensitive_to_fields(
        seed in any::<u8>(),
        components in proptest::collection::vec(arb_visible_component(), 1..4),
        profile in arb_profile(),
        target in proptest::collection::vec(any::<u8>(), 0..64),
        source in arb_label(),
        scope in arb_label(),
        freshness in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let path = NamePath::new(components, profile).unwrap();
        let c1 = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key,
        )
        .unwrap();
        let c2 = NameCandidate::sign(
            path,
            target,
            source,
            scope,
            freshness.wrapping_add(1),
            &key,
        )
        .unwrap();

        prop_assert!(c1.verify().is_ok());
        prop_assert_eq!(c1.canonical_bytes().unwrap(), c1.canonical_bytes().unwrap());
        prop_assert_eq!(c1.candidate_id().unwrap(), c1.candidate_id().unwrap());
        prop_assert_ne!(c1.candidate_id().unwrap(), c2.candidate_id().unwrap());
    }

    /// `NameCandidateStore::query` is invariant to insertion order, preserves
    /// colliding candidates without collapsing them, and strictly isolates
    /// comparison profiles and authorized signers.
    #[test]
    fn store_query_is_permutation_invariant_and_preserves_collisions(
        entries in proptest::collection::vec(
            (0usize..4, arb_profile(), 0u8..3, any::<u8>()),
            1..12,
        ),
        auth_mask in 0u8..8,
        query_profile in arb_profile(),
    ) {
        let spellings = ["Alpha", "alpha", "ＡＬＰＨＡ", "beta"];
        let keys = [
            SigningKey::from_bytes(&[10; 32]),
            SigningKey::from_bytes(&[20; 32]),
            SigningKey::from_bytes(&[30; 32]),
        ];

        let mut candidates = Vec::with_capacity(entries.len());
        for (idx, (sp, prof, signer_idx, payload)) in entries.into_iter().enumerate() {
            let path = NamePath::new([spellings[sp]], prof).unwrap();
            let c = NameCandidate::sign(
                path,
                vec![payload],
                format!("src-{idx}"),
                "scope-a",
                idx as u64,
                &keys[usize::from(signer_idx)],
            )
            .unwrap();
            candidates.push(c);
        }

        let mut forward = NameCandidateStore::default();
        for c in &candidates {
            forward.insert(c.clone()).unwrap();
        }
        let mut reverse = NameCandidateStore::default();
        for c in candidates.iter().rev() {
            reverse.insert(c.clone()).unwrap();
        }

        let mut authorized = BTreeSet::new();
        for (bit, key) in keys.iter().enumerate() {
            if (auth_mask & (1u8 << bit)) != 0 {
                authorized.insert(key.verifying_key().to_bytes());
            }
        }

        let probe = NamePath::new(["alpha"], query_profile).unwrap();
        let res_fwd = forward.query(&probe, &authorized).unwrap();
        let res_rev = reverse.query(&probe, &authorized).unwrap();
        prop_assert_eq!(&res_fwd, &res_rev);

        // Results must be sorted by candidate_id digest and match profile + authorization.
        let digests: Vec<Vec<u8>> = res_fwd
            .iter()
            .map(|c| c.candidate_id().unwrap().digest().to_vec())
            .collect();
        let mut sorted_digests = digests.clone();
        sorted_digests.sort();
        prop_assert_eq!(digests, sorted_digests);

        for c in &res_fwd {
            prop_assert!(authorized.contains(c.signer()));
            prop_assert_eq!(c.name().profile(), query_profile);
            prop_assert_eq!(c.name().comparison_key(), probe.comparison_key());
        }
    }
}
