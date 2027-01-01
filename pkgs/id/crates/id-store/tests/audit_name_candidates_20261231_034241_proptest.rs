//! Property-based audit suite for [`id_store::name_candidates`].
//!
//! Covers `NamePath` spelling preservation and validation, `ComparisonProfile`
//! (`Exact` vs `NfkcCaseFold`) idempotence and equivalence classes,
//! `MAX_LABEL_BYTES` boundary checks on `source` and `scope`, deterministic
//! Ed25519 signing / `canonical_bytes` / `candidate_id` field commitment, and
//! `NameCandidateStore` collision preservation, authorization filtering,
//! profile isolation, and insertion-order permutation invariance.
//!
//! Refs #30372, Refs #4405.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NAME_CANDIDATE_DOMAIN, NameCandidate, NameCandidateError,
    NameCandidateStore, NamePath, RECORD_VERSION,
};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = ComparisonProfile> {
    prop_oneof![
        Just(ComparisonProfile::Exact),
        Just(ComparisonProfile::NfkcCaseFold),
    ]
}

fn arb_visible_char() -> impl Strategy<Value = char> {
    prop_oneof![
        proptest::char::range('a', 'z'),
        proptest::char::range('A', 'Z'),
        proptest::char::range('0', '9'),
        Just('-'),
        Just('_'),
        Just('.'),
        Just(' '),
        Just('ß'),
        Just('ẞ'),
        Just('ς'),
        Just('σ'),
        Just('Σ'),
        Just('ſ'),
        Just('ﬀ'),
        Just('ﬁ'),
        Just('ﬂ'),
        Just('ﬃ'),
        Just('ﬄ'),
        Just('ﬅ'),
        Just('ﬆ'),
        Just('é'),
        Just('É'),
        Just('ᏸ'),
        Just('Ᏸ'),
        Just('ꭰ'),
        Just('ᾀ'),
        Just('ᾈ'),
        Just('Ｄ'),
    ]
}

fn arb_component() -> impl Strategy<Value = String> {
    proptest::collection::vec(arb_visible_char(), 1..=16)
        .prop_map(|chars| chars.into_iter().collect())
}

fn arb_components() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec(arb_component(), 1..=5)
}

fn arb_label() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z'),
            proptest::char::range('A', 'Z'),
            proptest::char::range('0', '9'),
            Just(':'),
            Just('/'),
            Just('-'),
            Just('_'),
            Just('.'),
        ],
        1..=48,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_control_char() -> impl Strategy<Value = char> {
    prop_oneof![
        proptest::char::range('\u{0000}', '\u{001F}'),
        proptest::char::range('\u{007F}', '\u{009F}'),
    ]
}

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn sorted_digests(candidates: &[NameCandidate]) -> Result<Vec<Vec<u8>>, TestCaseError> {
    let mut digests = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let Ok(id) = candidate.candidate_id() else {
            return Err(TestCaseError::fail("candidate_id failed"));
        };
        digests.push(id.digest().to_vec());
    }
    Ok(digests)
}

proptest! {
    #[test]
    fn prop_name_path_preserves_exact_spelling_and_profile(
        components in arb_components(),
        profile in arb_profile(),
    ) {
        let Ok(path) = NamePath::new(components.clone(), profile) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        prop_assert_eq!(path.components(), components.as_slice());
        prop_assert_eq!(path.profile(), profile);
        let key = path.comparison_key();
        prop_assert_eq!(key.len(), components.len());
        if profile == ComparisonProfile::Exact {
            prop_assert_eq!(key, components);
        }
    }

    #[test]
    fn prop_name_path_rejects_empty_and_control_characters(
        prefix in "[a-zA-Z0-9]{0,8}",
        ctrl in arb_control_char(),
        suffix in "[a-zA-Z0-9]{0,8}",
        profile in arb_profile(),
    ) {
        let empty_res = NamePath::new(Vec::<String>::new(), profile);
        prop_assert!(matches!(empty_res, Err(NameCandidateError::Invalid(_))));

        let empty_comp_res = NamePath::new([String::from("valid"), String::new()], profile);
        prop_assert!(matches!(empty_comp_res, Err(NameCandidateError::Invalid(_))));

        let mut bad_comp = String::with_capacity(prefix.len().saturating_add(suffix.len()).saturating_add(4));
        bad_comp.push_str(&prefix);
        bad_comp.push(ctrl);
        bad_comp.push_str(&suffix);
        let ctrl_res = NamePath::new([bad_comp], profile);
        prop_assert!(matches!(ctrl_res, Err(NameCandidateError::Invalid(_))));
    }

    #[test]
    fn prop_nfkc_case_fold_is_idempotent_and_unifies_equivalents(
        components in arb_components(),
    ) {
        let Ok(path) = NamePath::new(components.clone(), ComparisonProfile::NfkcCaseFold) else {
            return Err(TestCaseError::fail("valid NfkcCaseFold NamePath rejected"));
        };
        // Stored components must remain byte-for-byte identical to original input.
        prop_assert_eq!(path.components(), components.as_slice());

        let first_key = path.comparison_key();
        let Ok(refolded_path) = NamePath::new(first_key.clone(), ComparisonProfile::NfkcCaseFold) else {
            return Err(TestCaseError::fail("folded comparison key must be a valid NamePath"));
        };
        prop_assert_eq!(refolded_path.comparison_key(), first_key);

        // Known full Unicode case-folding equivalence pairs must produce equal keys.
        let pairs = [
            ("Straße", "STRASSE"),
            ("STRAẞE", "strasse"),
            ("ΣΣς", "σσσ"),
            ("ſecret", "SECRET"),
            ("ﬀect", "FFECT"),
            ("ᏸᏹ", "ᏰᏱ"),
            ("ᾈ", "ᾀ"),
            ("Ｄｏｃ", "doc"),
        ];
        for (left, right) in pairs {
            let Ok(left_path) = NamePath::new([left], ComparisonProfile::NfkcCaseFold) else {
                return Err(TestCaseError::fail("left equivalence fixture rejected"));
            };
            let Ok(right_path) = NamePath::new([right], ComparisonProfile::NfkcCaseFold) else {
                return Err(TestCaseError::fail("right equivalence fixture rejected"));
            };
            prop_assert_eq!(left_path.comparison_key(), right_path.comparison_key());
            prop_assert_eq!(left_path.components(), &[left.to_owned()]);
            prop_assert_eq!(right_path.components(), &[right.to_owned()]);
        }
    }

    #[test]
    fn prop_label_bounds_enforced_at_max_label_bytes(
        valid_len in 1usize..=MAX_LABEL_BYTES,
        overflow_extra in 1usize..=32,
        ctrl in arb_control_char(),
        seed in any::<[u8; 32]>(),
    ) {
        let key = signing_key_from_seed(seed);
        let Ok(path) = NamePath::new(["alpha"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };

        let exact_label = "a".repeat(valid_len);
        let ok_res = NameCandidate::sign(
            path.clone(),
            vec![1, 2, 3],
            exact_label.clone(),
            exact_label,
            42,
            &key,
        );
        prop_assert!(ok_res.is_ok());

        let too_long = "b".repeat(MAX_LABEL_BYTES.saturating_add(overflow_extra));
        let bad_source = NameCandidate::sign(
            path.clone(),
            vec![1],
            too_long.clone(),
            "scope",
            1,
            &key,
        );
        prop_assert!(matches!(bad_source, Err(NameCandidateError::Invalid(_))));

        let bad_scope = NameCandidate::sign(
            path.clone(),
            vec![1],
            "source",
            too_long,
            1,
            &key,
        );
        prop_assert!(matches!(bad_scope, Err(NameCandidateError::Invalid(_))));

        let empty_source = NameCandidate::sign(path.clone(), vec![], "", "scope", 0, &key);
        prop_assert!(matches!(empty_source, Err(NameCandidateError::Invalid(_))));

        let empty_scope = NameCandidate::sign(path.clone(), vec![], "source", "", 0, &key);
        prop_assert!(matches!(empty_scope, Err(NameCandidateError::Invalid(_))));

        let mut ctrl_label = String::from("lbl");
        ctrl_label.push(ctrl);
        let bad_ctrl = NameCandidate::sign(path, vec![], ctrl_label, "scope", 0, &key);
        prop_assert!(matches!(bad_ctrl, Err(NameCandidateError::Invalid(_))));
    }

    #[test]
    fn prop_signed_candidate_verifies_and_has_deterministic_identity(
        components in arb_components(),
        profile in arb_profile(),
        target in proptest::collection::vec(any::<u8>(), 0..=128),
        source in arb_label(),
        scope in arb_label(),
        freshness in prop_oneof![Just(0u64), any::<u64>(), Just(u64::MAX)],
        seed in any::<[u8; 32]>(),
    ) {
        let key = signing_key_from_seed(seed);
        let Ok(path) = NamePath::new(components, profile) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        let Ok(c1) = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key,
        ) else {
            return Err(TestCaseError::fail("sign c1 failed"));
        };
        let Ok(c2) = NameCandidate::sign(
            path.clone(),
            target.clone(),
            source.clone(),
            scope.clone(),
            freshness,
            &key,
        ) else {
            return Err(TestCaseError::fail("sign c2 failed"));
        };

        prop_assert!(c1.verify().is_ok());
        prop_assert_eq!(c1.name(), &path);
        prop_assert_eq!(c1.target(), target.as_slice());
        prop_assert_eq!(c1.source(), source.as_str());
        prop_assert_eq!(c1.scope(), scope.as_str());
        prop_assert_eq!(c1.signer(), &key.verifying_key().to_bytes());
        prop_assert_eq!(&c1, &c2);

        let Ok(b1) = c1.canonical_bytes() else {
            return Err(TestCaseError::fail("canonical_bytes c1 failed"));
        };
        let Ok(b2) = c2.canonical_bytes() else {
            return Err(TestCaseError::fail("canonical_bytes c2 failed"));
        };
        prop_assert_eq!(&b1, &b2);

        let Ok(id1) = c1.candidate_id() else {
            return Err(TestCaseError::fail("candidate_id c1 failed"));
        };
        let Ok(id2) = c2.candidate_id() else {
            return Err(TestCaseError::fail("candidate_id c2 failed"));
        };
        prop_assert_eq!(id1, id2);
    }

    #[test]
    fn prop_candidate_id_commits_to_all_signed_fields(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        target_a in proptest::collection::vec(any::<u8>(), 1..=32),
        freshness in 0u64..u64::MAX,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = signing_key_from_seed(seed_a);
        let key_b = signing_key_from_seed(seed_b);

        let Ok(path_exact) = NamePath::new(["docs", "spec"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("path_exact failed"));
        };
        let Ok(path_fold) = NamePath::new(["docs", "spec"], ComparisonProfile::NfkcCaseFold) else {
            return Err(TestCaseError::fail("path_fold failed"));
        };
        let Ok(path_alt) = NamePath::new(["docs", "spec2"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("path_alt failed"));
        };

        let Ok(base) = NameCandidate::sign(
            path_exact.clone(),
            target_a.clone(),
            "src-a",
            "scope-a",
            freshness,
            &key_a,
        ) else {
            return Err(TestCaseError::fail("base sign failed"));
        };
        let Ok(base_id) = base.candidate_id() else {
            return Err(TestCaseError::fail("base candidate_id failed"));
        };

        let mut target_b = target_a;
        target_b.push(0xFF);

        let variants = [
            NameCandidate::sign(path_fold, base.target().to_vec(), "src-a", "scope-a", freshness, &key_a),
            NameCandidate::sign(path_alt, base.target().to_vec(), "src-a", "scope-a", freshness, &key_a),
            NameCandidate::sign(path_exact.clone(), target_b, "src-a", "scope-a", freshness, &key_a),
            NameCandidate::sign(path_exact.clone(), base.target().to_vec(), "src-b", "scope-a", freshness, &key_a),
            NameCandidate::sign(path_exact.clone(), base.target().to_vec(), "src-a", "scope-b", freshness, &key_a),
            NameCandidate::sign(path_exact.clone(), base.target().to_vec(), "src-a", "scope-a", freshness.saturating_add(1), &key_a),
            NameCandidate::sign(path_exact, base.target().to_vec(), "src-a", "scope-a", freshness, &key_b),
        ];

        for variant_res in variants {
            let Ok(variant) = variant_res else {
                return Err(TestCaseError::fail("variant sign failed"));
            };
            let Ok(variant_id) = variant.candidate_id() else {
                return Err(TestCaseError::fail("variant candidate_id failed"));
            };
            prop_assert_ne!(base_id, variant_id);
        }
    }

    #[test]
    fn prop_store_preserves_collisions_and_is_permutation_invariant(
        seeds in proptest::collection::vec(any::<[u8; 32]>(), 2..=6),
        freshnesses in proptest::collection::vec(any::<u64>(), 2..=6),
    ) {
        let count = seeds.len().min(freshnesses.len());
        let spellings = ["Straße", "STRASSE", "STRAẞE", "strasse", "Strasse", "sTrAsSe"];
        let mut candidates = Vec::with_capacity(count);
        let mut authorized = BTreeSet::new();

        for idx in 0..count {
            let Some(seed) = seeds.get(idx).copied() else {
                return Err(TestCaseError::fail("seed index out of bounds"));
            };
            let Some(freshness) = freshnesses.get(idx).copied() else {
                return Err(TestCaseError::fail("freshness index out of bounds"));
            };
            let Some(spelling) = spellings.get(idx).copied() else {
                return Err(TestCaseError::fail("spelling index out of bounds"));
            };
            let key = signing_key_from_seed(seed);
            authorized.insert(key.verifying_key().to_bytes());
            let Ok(path) = NamePath::new([spelling], ComparisonProfile::NfkcCaseFold) else {
                return Err(TestCaseError::fail("spelling path rejected"));
            };
            let target = vec![u8::try_from(idx).unwrap_or(0), 0xAB];
            let Ok(cand) = NameCandidate::sign(path, target, "audit-src", "ns:root", freshness, &key) else {
                return Err(TestCaseError::fail("candidate sign failed"));
            };
            candidates.push(cand);
        }

        let mut store_fwd = NameCandidateStore::default();
        for cand in &candidates {
            prop_assert!(store_fwd.insert(cand.clone()).is_ok());
        }

        let mut store_rev = NameCandidateStore::default();
        for cand in candidates.iter().rev() {
            prop_assert!(store_rev.insert(cand.clone()).is_ok());
        }

        let Ok(query_path) = NamePath::new(["strasse"], ComparisonProfile::NfkcCaseFold) else {
            return Err(TestCaseError::fail("query path rejected"));
        };
        let Ok(res_fwd) = store_fwd.query(&query_path, &authorized) else {
            return Err(TestCaseError::fail("forward query failed"));
        };
        let Ok(res_rev) = store_rev.query(&query_path, &authorized) else {
            return Err(TestCaseError::fail("reverse query failed"));
        };

        prop_assert_eq!(res_fwd.len(), count);
        prop_assert_eq!(&res_fwd, &res_rev);

        let digests = sorted_digests(&res_fwd)?;
        for pair in digests.windows(2) {
            if let (Some(left), Some(right)) = (pair.first(), pair.get(1)) {
                prop_assert!(left <= right);
            }
        }
    }

    #[test]
    fn prop_store_enforces_authorized_signer_allowlist(
        seed_allowed in any::<[u8; 32]>(),
        seed_denied in any::<[u8; 32]>(),
        components in arb_components(),
        profile in arb_profile(),
    ) {
        prop_assume!(seed_allowed != seed_denied);
        let key_allowed = signing_key_from_seed(seed_allowed);
        let key_denied = signing_key_from_seed(seed_denied);
        let Ok(path) = NamePath::new(components, profile) else {
            return Err(TestCaseError::fail("valid path rejected"));
        };

        let Ok(c_allowed) = NameCandidate::sign(path.clone(), vec![1], "src", "scope", 10, &key_allowed) else {
            return Err(TestCaseError::fail("allowed sign failed"));
        };
        let Ok(c_denied) = NameCandidate::sign(path.clone(), vec![2], "src", "scope", 20, &key_denied) else {
            return Err(TestCaseError::fail("denied sign failed"));
        };

        let mut store = NameCandidateStore::default();
        prop_assert!(store.insert(c_allowed.clone()).is_ok());
        prop_assert!(store.insert(c_denied).is_ok());

        let empty_set = BTreeSet::new();
        let Ok(empty_hits) = store.query(&path, &empty_set) else {
            return Err(TestCaseError::fail("empty allowlist query failed"));
        };
        prop_assert!(empty_hits.is_empty());

        let mut allow_one = BTreeSet::new();
        allow_one.insert(*c_allowed.signer());
        let Ok(one_hits) = store.query(&path, &allow_one) else {
            return Err(TestCaseError::fail("single allowlist query failed"));
        };
        prop_assert_eq!(one_hits, vec![c_allowed]);
    }

    #[test]
    fn prop_store_isolates_comparison_profiles(
        components in arb_components(),
        seed in any::<[u8; 32]>(),
    ) {
        let key = signing_key_from_seed(seed);
        let Ok(path_exact) = NamePath::new(components.clone(), ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("exact path rejected"));
        };
        let Ok(path_fold) = NamePath::new(components, ComparisonProfile::NfkcCaseFold) else {
            return Err(TestCaseError::fail("fold path rejected"));
        };

        let Ok(c_exact) = NameCandidate::sign(path_exact.clone(), vec![0x01], "src", "scope", 1, &key) else {
            return Err(TestCaseError::fail("exact sign failed"));
        };
        let Ok(c_fold) = NameCandidate::sign(path_fold.clone(), vec![0x02], "src", "scope", 2, &key) else {
            return Err(TestCaseError::fail("fold sign failed"));
        };

        let mut store = NameCandidateStore::default();
        prop_assert!(store.insert(c_exact.clone()).is_ok());
        prop_assert!(store.insert(c_fold.clone()).is_ok());

        let mut authorized = BTreeSet::new();
        authorized.insert(key.verifying_key().to_bytes());

        let Ok(exact_hits) = store.query(&path_exact, &authorized) else {
            return Err(TestCaseError::fail("exact query failed"));
        };
        let Ok(fold_hits) = store.query(&path_fold, &authorized) else {
            return Err(TestCaseError::fail("fold query failed"));
        };

        prop_assert_eq!(exact_hits, vec![c_exact]);
        prop_assert_eq!(fold_hits, vec![c_fold]);
    }
}

#[test]
fn contract_constants_and_error_display_are_non_empty() {
    assert_eq!(NAME_CANDIDATE_DOMAIN, "id.name-candidate/v1");
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(MAX_LABEL_BYTES, 256);

    let errors = [
        NameCandidateError::Invalid("contract violation"),
        NameCandidateError::BadKey,
        NameCandidateError::BadSignature,
    ];
    for err in errors {
        assert!(!format!("{err}").is_empty());
    }
}
