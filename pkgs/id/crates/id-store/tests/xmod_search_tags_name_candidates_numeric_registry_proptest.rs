//! Cross-module property-based integration tests for `search`, `tags`,
//! `name_candidates`, and `numeric_registry` (Phase 4, Run 31).
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::numeric_value::{BigInt, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue};
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError,
};
use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, LocalClaim, TagScope};
use id_store::tags::TagValue;
use p2panda_core::Hash;
use proptest::prelude::*;

fn make_claim(author: [u8; 32], subject: [u8; 32], name: &str, value: Option<&str>) -> Claim {
    let subject_hash = Hash::from_bytes(subject);
    let id = LocalClaim::id_for(&author, &subject_hash, name, value);
    Claim {
        id,
        author,
        subject: subject_hash,
        name: name.to_owned(),
        value: value.map(str::to_owned),
        scope: TagScope::Shared,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn search_is_permutation_invariant_and_respects_value_match(
        author_a in any::<[u8; 32]>(),
        author_b in any::<[u8; 32]>(),
        subj_a in any::<[u8; 32]>(),
        subj_b in any::<[u8; 32]>(),
        tag_name in "[a-z]{1,12}",
        val_a in "[a-z0-9]{1,12}",
    ) {
        let c1 = make_claim(author_a, subj_a, &tag_name, Some(&val_a));
        let c2 = make_claim(author_b, subj_b, &tag_name, None);
        let forward = vec![c1.clone(), c2.clone()];
        let reversed = vec![c2, c1];

        let hits_any_fwd = search(&forward, &tag_name, ValueMatch::Any);
        let hits_any_rev = search(&reversed, &tag_name, ValueMatch::Any);
        prop_assert_eq!(hits_any_fwd, hits_any_rev);

        let hits_bare = search(&forward, &tag_name, ValueMatch::Bare);
        prop_assert!(hits_bare.iter().any(|h| h.subject == Hash::from_bytes(subj_b)), "assertion failed");
        prop_assert!(hits_bare.iter().all(|h| h.claims.iter().all(|c| c.value.is_none())), "assertion failed");

        let hits_exact = search(&forward, &tag_name, ValueMatch::Exact(&val_a));
        prop_assert!(hits_exact.iter().any(|h| h.subject == Hash::from_bytes(subj_a)), "assertion failed");
        prop_assert!(hits_exact.iter().all(|h| h.claims.iter().all(|c| c.value.as_deref() == Some(val_a.as_str()))), "assertion failed");

        let kind_hits = search_terms(
            &forward,
            &[
                Term::Name { name: &tag_name, value: ValueMatch::Any },
                Term::SubjectKind("document.put"),
            ],
            |s| (*s == Hash::from_bytes(subj_a)).then(|| "document.put".to_owned()),
        );
        prop_assert_eq!(kind_hits.len(), 1);
        prop_assert_eq!(kind_hits[0].subject, Hash::from_bytes(subj_a));
    }

    #[test]
    fn tag_value_round_trip_and_utf8_safe_truncation(
        raw in prop::collection::vec(any::<u8>(), 0..96),
        max_len in 0usize..64,
    ) {
        let tv = TagValue::from_bytes(raw.clone());
        prop_assert_eq!(tv.as_bytes(), raw.as_slice());
        prop_assert_eq!(tv.is_utf8(), tv.as_str().is_some());
        let trunc = tv.display_truncated(max_len);
        if raw.len() <= max_len {
            prop_assert_eq!(trunc, tv.display_lossy());
        } else {
            prop_assert!(trunc.ends_with("..."), "assertion failed");
        }
        prop_assert_eq!(tv.into_bytes(), raw);
    }

    #[test]
    fn name_candidate_sign_verify_and_collision_preserving_query(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        comp in "[A-Za-z]{1,12}",
        target_a in prop::collection::vec(any::<u8>(), 1..32),
        target_b in prop::collection::vec(any::<u8>(), 1..32),
        freshness in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let path_upper = NamePath::new([comp.to_uppercase()], ComparisonProfile::NfkcCaseFold)?;
        let path_lower = NamePath::new([comp.to_lowercase()], ComparisonProfile::NfkcCaseFold)?;
        prop_assert_eq!(path_upper.components(), &[comp.to_uppercase()]);
        prop_assert_eq!(path_upper.comparison_key(), path_lower.comparison_key());

        let cand_a = NameCandidate::sign(
            path_upper.clone(),
            target_a,
            "local-source",
            "ns.scope",
            freshness,
            &key_a,
        )?;
        let cand_b = NameCandidate::sign(
            path_lower.clone(),
            target_b,
            "peer-source",
            "ns.scope",
            freshness,
            &key_b,
        )?;
        cand_a.verify()?;
        cand_b.verify()?;

        let mut store = NameCandidateStore::default();
        store.insert(cand_a.clone())?;
        store.insert(cand_b.clone())?;

        let mut authorized = BTreeSet::new();
        authorized.insert(*cand_a.signer());
        authorized.insert(*cand_b.signer());
        let results = store.query(&path_lower, &authorized)?;
        prop_assert_eq!(results.len(), 2);

        let oversized = "x".repeat(MAX_LABEL_BYTES + 1);
        let err = NameCandidate::sign(path_upper, vec![1], oversized, "scope", 1, &key_a);
        prop_assert!(matches!(err, Err(NameCandidateError::Invalid(_))), "assertion failed");
    }

    #[test]
    fn numeric_registry_admits_allowed_kinds_and_rejects_disallowed(
        n in any::<i64>(),
        exp in -16i64..=16i64,
    ) {
        let ordered = NumericRegistry::new(NumericNamespacePolicy::ordered());
        prop_assert_eq!(ordered.policy().allowed_kinds, ALL_KINDS);

        let int_val = NumericValue::integer(BigInt::from_i64(n));
        let dec_val = NumericValue::decimal(&BigInt::from_i64(n), &BigInt::from_i64(exp));
        let admitted_int = ordered.admit(int_val.clone())?;
        prop_assert_eq!(admitted_int.value(), &int_val);
        let admitted_dec = ordered.admit(dec_val.clone())?;
        prop_assert_eq!(admitted_dec.value(), &dec_val);

        let int_only = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            1 << KIND_INTEGER,
            NumericLimits { max_magnitude_bytes: 64 },
        ));
        prop_assert!(int_only.admit(int_val).is_ok(), "assertion failed");
        let err = int_only.admit(dec_val);
        prop_assert!(matches!(
            err,
            Err(NumericRegistryError::KindNotAllowed { kind }) if kind == KIND_DECIMAL
        ), "assertion failed");
    }
}
