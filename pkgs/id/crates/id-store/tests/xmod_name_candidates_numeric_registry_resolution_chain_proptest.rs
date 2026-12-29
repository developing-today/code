//! Cross-module property-based integration tests spanning `name_candidates`,
//! `numeric_registry`, and `resolution_chain` in `id-store`.
//!
//! Covers end-to-end invariants across signed name candidate storage,
//! numeric namespace admission, and priority/quorum resolution chains:
//! 1. `NamePath` comparison profile (`Exact` vs `NfkcCaseFold`), control/empty
//!    rejection, and `MAX_LABEL_BYTES` boundary checks on `NameCandidate::sign`.
//! 2. `NameCandidateStore` insertion-order invariance, collision preservation,
//!    profile isolation, and authorized-signer gating.
//! 3. `resolve_priority` lowest-index upstream selection, collision
//!    preservation, and unauthorized-signer skipping.
//! 4. `resolve_quorum` k-of-n distinct-upstream counting (immune to single-
//!    upstream candidate flooding), `QuorumPolicy::new(0)` rejection, and
//!    `required > upstreams.len()` error handling.
//! 5. `NumericRegistry::admit` kind-mask enforcement (`KIND_INTEGER` /
//!    `KIND_DECIMAL`) and `max_magnitude_bytes` resource-budget boundaries.
//! 6. End-to-end bridge routing admitted `NumericKey` target bytes through
//!    signed `NameCandidateStore`s and both `resolve_priority` and
//!    `resolve_quorum`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::numeric_value::{BigInt, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue};
use proptest::prelude::*;

use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};

fn key_from_u8(b: u8) -> SigningKey {
    SigningKey::from_bytes(&[b; 32])
}

fn apply_permutation<T: Clone>(items: &[T], keys: &[u64]) -> Vec<T> {
    let mut indexed: Vec<(u64, usize, T)> = items
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, item)| (keys.get(i).copied().unwrap_or(i as u64), i, item))
        .collect();
    indexed.sort_by_key(|(k, i, _)| (*k, *i));
    indexed.into_iter().map(|(_, _, item)| item).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `NamePath` enforces non-empty, control-free components and distinguishes
    /// `Exact` vs `NfkcCaseFold`; `NameCandidate::sign` enforces
    /// `1..=MAX_LABEL_BYTES` on `source` and `scope`.
    #[test]
    fn name_path_profile_comparison_key_and_label_boundary_invariants(
        raw in "[a-zA-Z][a-zA-Z0-9_-]{0,16}",
        valid_len in 1usize..=MAX_LABEL_BYTES,
        over_len in (MAX_LABEL_BYTES + 1)..=(MAX_LABEL_BYTES + 24),
        freshness in 0u64..1_000_000,
    ) {
        let empty: [&str; 0] = [];
        prop_assert!(matches!(
            NamePath::new(empty, ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ), "assertion failed");
        prop_assert!(matches!(
            NamePath::new(["ok", "bad\x07ctrl"], ComparisonProfile::NfkcCaseFold),
            Err(NameCandidateError::Invalid(_))
        ), "assertion failed");

        let lower = raw.to_ascii_lowercase();
        let upper = raw.to_ascii_uppercase();
        let p_fold_lo = NamePath::new([lower.as_str()], ComparisonProfile::NfkcCaseFold).unwrap();
        let p_fold_hi = NamePath::new([upper.as_str()], ComparisonProfile::NfkcCaseFold).unwrap();
        prop_assert_eq!(p_fold_lo.comparison_key(), p_fold_hi.comparison_key());
        prop_assert_eq!(p_fold_hi.components(), &[upper.clone()]);

        let p_exact_lo = NamePath::new([lower.as_str()], ComparisonProfile::Exact).unwrap();
        let p_exact_hi = NamePath::new([upper.as_str()], ComparisonProfile::Exact).unwrap();
        if lower != upper {
            prop_assert_ne!(p_exact_lo.comparison_key(), p_exact_hi.comparison_key());
        }

        let key = key_from_u8(1);
        let valid_label = "s".repeat(valid_len);
        let over_label = "s".repeat(over_len);

        let cand = NameCandidate::sign(
            p_fold_lo.clone(),
            vec![1, 2, 3],
            valid_label.clone(),
            valid_label.clone(),
            freshness,
            &key,
        )
        .unwrap();
        prop_assert!(cand.verify().is_ok(), "assertion failed");

        prop_assert!(NameCandidate::sign(
            p_fold_lo.clone(),
            vec![1],
            "",
            valid_label.clone(),
            freshness,
            &key,
        )
        .is_err(), "assertion failed");
        prop_assert!(NameCandidate::sign(
            p_fold_lo,
            vec![1],
            over_label,
            valid_label,
            freshness,
            &key,
        )
        .is_err(), "assertion failed");
    }

    /// `NameCandidateStore::query` is invariant to insertion order, preserves
    /// collisions, isolates profiles, and excludes unauthorized signers.
    #[test]
    fn name_candidate_store_insertion_order_invariance_and_signer_gating(
        n_auth in 1usize..=4,
        n_unauth in 0usize..=3,
        perm_keys in prop::collection::vec(any::<u64>(), 8..=12),
    ) {
        let auth_key = key_from_u8(10);
        let unauth_key = key_from_u8(20);
        let query_fold = NamePath::new(["Users", "Alice"], ComparisonProfile::NfkcCaseFold).unwrap();
        let query_exact = NamePath::new(["users", "alice"], ComparisonProfile::Exact).unwrap();

        let mut all = Vec::new();
        for i in 0..n_auth {
            let c = NameCandidate::sign(
                NamePath::new(["users", "alice"], ComparisonProfile::NfkcCaseFold).unwrap(),
                vec![i as u8],
                format!("src-{i}"),
                "scope-a",
                i as u64,
                &auth_key,
            )
            .unwrap();
            all.push(c);
        }
        for j in 0..n_unauth {
            let c = NameCandidate::sign(
                NamePath::new(["users", "alice"], ComparisonProfile::NfkcCaseFold).unwrap(),
                vec![100 + j as u8],
                format!("unauth-{j}"),
                "scope-a",
                j as u64,
                &unauth_key,
            )
            .unwrap();
            all.push(c);
        }

        let mut store_a = NameCandidateStore::default();
        for c in &all {
            store_a.insert(c.clone()).unwrap();
        }
        let mut store_b = NameCandidateStore::default();
        for c in apply_permutation(&all, &perm_keys) {
            store_b.insert(c).unwrap();
        }

        let mut allowed = BTreeSet::new();
        allowed.insert(auth_key.verifying_key().to_bytes());

        let qa = store_a.query(&query_fold, &allowed).unwrap();
        let qb = store_b.query(&query_fold, &allowed).unwrap();
        prop_assert_eq!(&qa, &qb);
        prop_assert_eq!(qa.len(), n_auth);
        for c in &qa {
            prop_assert_eq!(c.signer(), &auth_key.verifying_key().to_bytes());
        }

        // Exact profile does not match NfkcCaseFold candidates.
        prop_assert!(store_a.query(&query_exact, &allowed).unwrap().is_empty(), "assertion failed");
    }

    /// `resolve_priority` returns all authorized candidates from the lowest-
    /// index upstream that has at least one match, skipping empty or
    /// unauthorized upstreams.
    #[test]
    fn resolve_priority_first_matching_upstream_and_collision_preservation(
        has_u0 in any::<bool>(),
        has_u1 in any::<bool>(),
        has_u2 in any::<bool>(),
        u1_collisions in 1usize..=3,
    ) {
        let query = NamePath::new(["service", "api"], ComparisonProfile::NfkcCaseFold).unwrap();
        let k0 = key_from_u8(30);
        let k1 = key_from_u8(31);
        let k2 = key_from_u8(32);
        let rogue = key_from_u8(99);

        let mut s0 = NameCandidateStore::default();
        let mut s1 = NameCandidateStore::default();
        let mut s2 = NameCandidateStore::default();

        // Always plant an unauthorized candidate in u0 to prove it is skipped.
        s0.insert(
            NameCandidate::sign(query.clone(), vec![0xff], "rogue", "s", 1, &rogue).unwrap(),
        )
        .unwrap();

        if has_u0 {
            s0.insert(NameCandidate::sign(query.clone(), vec![0], "u0", "s", 1, &k0).unwrap())
                .unwrap();
        }
        if has_u1 {
            for idx in 0..u1_collisions {
                s1.insert(
                    NameCandidate::sign(
                        query.clone(),
                        vec![1, idx as u8],
                        format!("u1-{idx}"),
                        "s",
                        idx as u64,
                        &k1,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        if has_u2 {
            s2.insert(NameCandidate::sign(query.clone(), vec![2], "u2", "s", 1, &k2).unwrap())
                .unwrap();
        }

        let a0: BTreeSet<[u8; 32]> = [k0.verifying_key().to_bytes()].into_iter().collect();
        let a1: BTreeSet<[u8; 32]> = [k1.verifying_key().to_bytes()].into_iter().collect();
        let a2: BTreeSet<[u8; 32]> = [k2.verifying_key().to_bytes()].into_iter().collect();

        let upstreams = [
            UpstreamCandidates {
                authority: "u0",
                store: &s0,
                authorized_signers: &a0,
            },
            UpstreamCandidates {
                authority: "u1",
                store: &s1,
                authorized_signers: &a1,
            },
            UpstreamCandidates {
                authority: "u2",
                store: &s2,
                authorized_signers: &a2,
            },
        ];

        let matched = resolve_priority(&query, &upstreams).unwrap();
        if has_u0 {
            let m = matched.expect("u0 should win");
            prop_assert_eq!(m.authority, "u0");
            prop_assert_eq!(m.candidates.len(), 1);
        } else if has_u1 {
            let m = matched.expect("u1 should win");
            prop_assert_eq!(m.authority, "u1");
            prop_assert_eq!(m.candidates.len(), u1_collisions);
        } else if has_u2 {
            let m = matched.expect("u2 should win");
            prop_assert_eq!(m.authority, "u2");
            prop_assert_eq!(m.candidates.len(), 1);
        } else {
            prop_assert!(matched.is_none(), "assertion failed");
        }
    }

    /// `resolve_quorum` counts distinct agreeing upstreams (never fooled by
    /// duplicate candidates inside one upstream), rejects `required == 0`, and
    /// rejects `required > upstreams.len()`.
    #[test]
    fn resolve_quorum_k_of_n_threshold_and_boundary_errors(
        agree_mask in prop::collection::vec(any::<bool>(), 3..=3),
        required in 1usize..=3,
        extra_copies in 0usize..=2,
    ) {
        prop_assert!(QuorumPolicy::new(0).is_err(), "assertion failed");

        let query = NamePath::new(["quorum", "key"], ComparisonProfile::Exact).unwrap();
        let target_agree = b"consensus-target".to_vec();
        let target_other = b"dissent-target".to_vec();

        let keys = [key_from_u8(40), key_from_u8(41), key_from_u8(42)];
        let auths: Vec<BTreeSet<[u8; 32]>> = keys
            .iter()
            .map(|k| [k.verifying_key().to_bytes()].into_iter().collect())
            .collect();
        let mut stores = vec![
            NameCandidateStore::default(),
            NameCandidateStore::default(),
            NameCandidateStore::default(),
        ];

        for i in 0..3 {
            let tgt = if agree_mask[i] {
                target_agree.clone()
            } else {
                target_other.clone()
            };
            // Insert 1 + extra_copies in each upstream to verify distinct-upstream counting.
            for copy in 0..=extra_copies {
                stores[i]
                    .insert(
                        NameCandidate::sign(
                            query.clone(),
                            tgt.clone(),
                            format!("u{i}-c{copy}"),
                            "q",
                            copy as u64,
                            &keys[i],
                        )
                        .unwrap(),
                    )
                    .unwrap();
            }
        }

        let upstreams = [
            UpstreamCandidates {
                authority: "u0",
                store: &stores[0],
                authorized_signers: &auths[0],
            },
            UpstreamCandidates {
                authority: "u1",
                store: &stores[1],
                authorized_signers: &auths[1],
            },
            UpstreamCandidates {
                authority: "u2",
                store: &stores[2],
                authorized_signers: &auths[2],
            },
        ];

        // Exceeding upstream count is an error.
        let too_high = QuorumPolicy::new(4).unwrap();
        prop_assert!(resolve_quorum(&query, &upstreams, too_high).is_err(), "assertion failed");

        let agree_count = agree_mask.iter().filter(|&&b| b).count();
        let dissent_count = 3 - agree_count;
        let policy = QuorumPolicy::new(required).unwrap();
        let res = resolve_quorum(&query, &upstreams, policy).unwrap();

        if agree_count < required && dissent_count < required {
            prop_assert!(res.is_none(), "assertion failed");
        } else {
            let m = res.expect("at least one target meets quorum");
            prop_assert!(m.agreeing_authorities.len() >= required, "assertion failed");
            if m.target == target_agree {
                prop_assert_eq!(m.agreeing_authorities.len(), agree_count);
            } else {
                prop_assert_eq!(m.target, target_other);
                prop_assert_eq!(m.agreeing_authorities.len(), dissent_count);
            }
        }
    }

    /// `NumericRegistry::admit` enforces the configured kind bitmask and
    /// `max_magnitude_bytes` budget cleanly.
    #[test]
    fn numeric_registry_kind_mask_and_magnitude_budget_boundaries(
        n in any::<i64>(),
        mask in 0u8..=ALL_KINDS,
        budget in 1usize..=8,
    ) {
        let policy = NumericNamespacePolicy::with_limits(
            mask,
            NumericLimits {
                max_magnitude_bytes: 64,
            },
        );
        let reg = NumericRegistry::new(policy);

        let int_val = NumericValue::integer(BigInt::from_i64(n));
        let int_allowed = (mask & (1 << KIND_INTEGER)) != 0;
        match reg.admit(int_val.clone()) {
            Ok(key) => {
                prop_assert!(int_allowed, "assertion failed");
                prop_assert_eq!(key.value(), &int_val);
            }
            Err(err) => {
                prop_assert!(!int_allowed, "assertion failed");
                prop_assert_eq!(err.clone(), NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER });
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }

        let dec_val = NumericValue::decimal(&BigInt::from_i64(n), &BigInt::zero());
        let dec_allowed = (mask & (1 << KIND_DECIMAL)) != 0;
        match reg.admit(dec_val.clone()) {
            Ok(key) => {
                prop_assert!(dec_allowed, "assertion failed");
                prop_assert_eq!(key.value(), &dec_val);
            }
            Err(err) => {
                prop_assert!(!dec_allowed, "assertion failed");
                prop_assert_eq!(err, NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL });
            }
        }

        // Oversized magnitude exceeds budget regardless of kind mask.
        let tight = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            ALL_KINDS,
            NumericLimits {
                max_magnitude_bytes: budget,
            },
        ));
        let oversized = NumericValue::integer(BigInt::from_be_magnitude(false, &vec![0xff; budget + 1]));
        let err = tight.admit(oversized).unwrap_err();
        prop_assert_eq!(err.code(), "resource_limit");
    }

    /// End-to-end bridge: an integer admitted through `NumericRegistry` supplies
    /// target bytes signed into `NameCandidateStore`s across 3 upstreams and
    /// resolved consistently by both `resolve_priority` and `resolve_quorum`.
    #[test]
    fn cross_module_numeric_key_bytes_routed_through_name_candidates_and_quorum_chain(
        val in any::<i64>(),
        label in "[a-z][a-z0-9]{1,10}",
    ) {
        let reg = NumericRegistry::new(NumericNamespacePolicy::ordered());
        let admitted = reg.admit(NumericValue::integer(BigInt::from_i64(val))).unwrap();
        prop_assert_eq!(admitted.value(), &NumericValue::integer(BigInt::from_i64(val)));

        let target_bytes = val.to_be_bytes().to_vec();
        let store_path = NamePath::new(["num", label.as_str()], ComparisonProfile::NfkcCaseFold).unwrap();
        let query_path = NamePath::new(["NUM", &label.to_ascii_uppercase()], ComparisonProfile::NfkcCaseFold).unwrap();

        let keys = [key_from_u8(50), key_from_u8(51), key_from_u8(52)];
        let auths: Vec<BTreeSet<[u8; 32]>> = keys
            .iter()
            .map(|k| [k.verifying_key().to_bytes()].into_iter().collect())
            .collect();
        let mut stores = vec![
            NameCandidateStore::default(),
            NameCandidateStore::default(),
            NameCandidateStore::default(),
        ];
        for i in 0..3 {
            let cand = NameCandidate::sign(
                store_path.clone(),
                target_bytes.clone(),
                format!("node-{i}"),
                "numeric-ns",
                100 + i as u64,
                &keys[i],
            )
            .unwrap();
            stores[i].insert(cand).unwrap();
        }

        let upstreams = [
            UpstreamCandidates {
                authority: "node-0",
                store: &stores[0],
                authorized_signers: &auths[0],
            },
            UpstreamCandidates {
                authority: "node-1",
                store: &stores[1],
                authorized_signers: &auths[1],
            },
            UpstreamCandidates {
                authority: "node-2",
                store: &stores[2],
                authorized_signers: &auths[2],
            },
        ];

        let prio = resolve_priority(&query_path, &upstreams).unwrap().expect("priority match");
        prop_assert_eq!(prio.authority, "node-0");
        prop_assert_eq!(prio.candidates[0].target(), target_bytes.as_slice());

        let quorum = resolve_quorum(&query_path, &upstreams, QuorumPolicy::new(2).unwrap())
            .unwrap()
            .expect("quorum match");
        prop_assert_eq!(quorum.target, target_bytes);
        prop_assert_eq!(quorum.agreeing_authorities, vec!["node-0", "node-1", "node-2"]);
        for cand in &quorum.candidates {
            prop_assert!(cand.verify().is_ok(), "assertion failed");
        }
    }
}
