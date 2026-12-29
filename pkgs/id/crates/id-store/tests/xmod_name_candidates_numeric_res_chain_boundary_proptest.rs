//! Cross-module boundary and adversarial property-based tests for
//! `name_candidates`, `numeric_registry`, and `resolution_chain` (Refs #4405).
//!
//! Covers:
//! - `NamePath` control/empty rejection, `NfkcCaseFold` spelling preservation,
//!   and `NameCandidate::sign` exact `MAX_LABEL_BYTES` (256) boundary
//! - `NameCandidateStore` profile isolation, collision preservation, and
//!   insertion-order-independent deterministic ordering
//! - `NumericRegistry::admit` kind-mask bit isolation (`KIND_INTEGER` /
//!   `KIND_DECIMAL`), error code stability, and `max_magnitude_bytes` boundary
//! - `resolve_priority` skipping + collision preservation and `resolve_quorum`
//!   flood resistance, `QuorumPolicy::new(0)` / over-sized quorum rejection,
//!   and deterministic `(earliest_upstream, target_bytes)` tie-breaking
//! - End-to-end routing of admitted `NumericKey` payloads through signed
//!   `NameCandidateStore`s and priority/quorum chains

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::numeric_value::{BigInt, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue};
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NameCandidate, NameCandidateError, NameCandidateStore,
    NamePath,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use proptest::prelude::*;

fn key_from_u8(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn prop_name_path_nfkc_casefold_preserves_original_spelling_and_rejects_controls(
        seg_a in "[A-Za-z0-9_-]{1,16}",
        seg_b in "[A-Za-z0-9_-]{1,16}",
        ctrl_byte in prop_oneof![Just('\0'), Just('\n'), Just('\r'), Just('\t'), Just('\x7f')],
        target in prop::collection::vec(any::<u8>(), 1..24),
        freshness in any::<u64>(),
        signer_seed in 1u8..250,
    ) {
        // Empty path and empty/control components are rejected.
        let empty: [&str; 0] = [];
        { let __pa = matches!(
            NamePath::new(empty, ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            NamePath::new(["valid", ""], ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };
        let mut with_ctrl = seg_a.clone();
        with_ctrl.push(ctrl_byte);
        { let __pa = matches!(
            NamePath::new([with_ctrl.as_str()], ComparisonProfile::NfkcCaseFold),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };

        // NfkcCaseFold folds case/compatibility forms without altering stored components.
        let upper = seg_a.to_uppercase();
        let lower = seg_a.to_lowercase();
        let p_upper = match NamePath::new([upper.as_str(), seg_b.as_str()], ComparisonProfile::NfkcCaseFold) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "upper path error: {e}");
                return Ok(());
            }
        };
        let p_lower = match NamePath::new([lower.as_str(), seg_b.to_lowercase().as_str()], ComparisonProfile::NfkcCaseFold) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "lower path error: {e}");
                return Ok(());
            }
        };
        prop_assert_eq!(p_upper.components(), &[upper, seg_b]);
        prop_assert_eq!(p_upper.profile(), ComparisonProfile::NfkcCaseFold);
        prop_assert_eq!(p_upper.comparison_key(), p_lower.comparison_key());

        // Exact MAX_LABEL_BYTES boundary on NameCandidate::sign.
        let key = key_from_u8(signer_seed);
        let max_label = "s".repeat(MAX_LABEL_BYTES);
        let over_label = "s".repeat(MAX_LABEL_BYTES + 1);

        let signed = NameCandidate::sign(
            p_upper.clone(),
            target.clone(),
            max_label.clone(),
            max_label.clone(),
            freshness,
            &key,
        );
        prop_assert!(signed.is_ok());
        if let Ok(cand) = signed {
            prop_assert!(cand.verify().is_ok());
            prop_assert_eq!(cand.source(), max_label.as_str());
            prop_assert_eq!(cand.scope(), max_label.as_str());
            prop_assert_eq!(cand.target(), target.as_slice());
            prop_assert_eq!(cand.signer(), &key.verifying_key().to_bytes());
            let id1 = cand.candidate_id();
            let id2 = cand.candidate_id();
            prop_assert!(id1.is_ok());
            prop_assert_eq!(id1.ok(), id2.ok());
        }

        prop_assert!(NameCandidate::sign(p_upper.clone(), target.clone(), "", "scope", freshness, &key).is_err());
        prop_assert!(NameCandidate::sign(p_upper.clone(), target.clone(), &over_label, "scope", freshness, &key).is_err());
        prop_assert!(NameCandidate::sign(p_upper.clone(), target.clone(), "src", "", freshness, &key).is_err());
        prop_assert!(NameCandidate::sign(p_upper.clone(), target.clone(), "src", &over_label, freshness, &key).is_err());
        prop_assert!(NameCandidate::sign(p_upper, target, &with_ctrl, "scope", freshness, &key).is_err());
    }

    #[test]
    fn prop_name_candidate_store_profile_isolation_and_multi_signer_determinism(
        label in "[a-z]{2,10}",
        targets in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..12), 2..6),
        freshness_base in 0u64..10_000,
    ) {
        let exact_path = match NamePath::new([label.as_str()], ComparisonProfile::Exact) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "exact path error: {e}");
                return Ok(());
            }
        };
        let fold_path = match NamePath::new([label.to_uppercase().as_str()], ComparisonProfile::NfkcCaseFold) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "fold path error: {e}");
                return Ok(());
            }
        };
        let fold_query = match NamePath::new([label.as_str()], ComparisonProfile::NfkcCaseFold) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "fold query error: {e}");
                return Ok(());
            }
        };

        let mut cands = Vec::new();
        let mut auth = BTreeSet::new();
        for (idx, t) in targets.iter().enumerate() {
            let k = key_from_u8((idx as u8).wrapping_add(10));
            auth.insert(k.verifying_key().to_bytes());
            let path = if idx % 2 == 0 {
                exact_path.clone()
            } else {
                fold_path.clone()
            };
            match NameCandidate::sign(path, t.clone(), "src", "scope", freshness_base + (idx as u64), &k) {
                Ok(c) => cands.push(c),
                Err(e) => {
                    prop_assert!(false, "sign error: {e}");
                    return Ok(());
                }
            }
        }

        let mut fwd_store = NameCandidateStore::default();
        for c in &cands {
            prop_assert!(fwd_store.insert(c.clone()).is_ok());
        }
        let mut rev_store = NameCandidateStore::default();
        for c in cands.iter().rev() {
            prop_assert!(rev_store.insert(c.clone()).is_ok());
        }

        // Exact and NfkcCaseFold queries remain strictly isolated and order-invariant.
        let fwd_exact = fwd_store.query(&exact_path, &auth);
        let rev_exact = rev_store.query(&exact_path, &auth);
        prop_assert_eq!(&fwd_exact, &rev_exact);
        if let Ok(list) = fwd_exact {
            let expected_exact = targets.len().div_ceil(2);
            prop_assert_eq!(list.len(), expected_exact);
            for c in list {
                prop_assert_eq!(c.name().profile(), ComparisonProfile::Exact);
            }
        }

        let fwd_fold = fwd_store.query(&fold_query, &auth);
        let rev_fold = rev_store.query(&fold_query, &auth);
        prop_assert_eq!(&fwd_fold, &rev_fold);
        if let Ok(list) = fwd_fold {
            let expected_fold = targets.len() / 2;
            prop_assert_eq!(list.len(), expected_fold);
            for c in list {
                prop_assert_eq!(c.name().profile(), ComparisonProfile::NfkcCaseFold);
            }
        }
    }

    #[test]
    fn prop_numeric_registry_kind_mask_bit_isolation_and_magnitude_budget_boundary(
        allow_int in any::<bool>(),
        allow_dec in any::<bool>(),
        n in any::<i64>(),
        budget in 2usize..16,
    ) {
        let ordered = NumericNamespacePolicy::ordered();
        prop_assert_eq!(ordered.version, POLICY_VERSION);
        prop_assert_eq!(ordered.allowed_kinds, ALL_KINDS);

        let mut mask = 0u8;
        if allow_int {
            mask |= 1 << KIND_INTEGER;
        }
        if allow_dec {
            mask |= 1 << KIND_DECIMAL;
        }
        let policy = NumericNamespacePolicy::with_limits(
            mask,
            NumericLimits {
                max_magnitude_bytes: budget,
            },
        );
        let reg = NumericRegistry::new(policy);
        prop_assert_eq!(reg.policy(), policy);

        let int_val = NumericValue::integer(BigInt::from_i64(n));
        let dec_val = NumericValue::decimal(&BigInt::from_i64(n), &BigInt::zero());

        if allow_int {
            // 8-byte i64 fits whenever budget >= 8.
            if budget >= 8 {
                let admitted = reg.admit(int_val.clone());
                prop_assert!(admitted.is_ok());
                if let Ok(k) = admitted {
                    prop_assert_eq!(k.value(), &int_val);
                }
            }
        } else {
            let err = reg.admit(int_val);
            prop_assert_eq!(
                err.clone(),
                Err(NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER })
            );
            if let Err(e) = err {
                prop_assert_eq!(e.code(), "kind_not_allowed");
            }
        }

        if allow_dec {
            if budget >= 8 {
                let admitted = reg.admit(dec_val.clone());
                prop_assert!(admitted.is_ok());
                if let Ok(k) = admitted {
                    prop_assert_eq!(k.value(), &dec_val);
                }
            }
        } else {
            let err = reg.admit(dec_val);
            prop_assert_eq!(
                err.clone(),
                Err(NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL })
            );
            if let Err(e) = &err {
                prop_assert_eq!(e.code(), "kind_not_allowed");
            }
        }

        // Exact magnitude boundary check when integers are allowed.
        if allow_int {
            let at_limit = NumericValue::integer(BigInt::from_be_magnitude(false, &vec![0x7f; budget]));
            let over_limit = NumericValue::integer(BigInt::from_be_magnitude(false, &vec![0x7f; budget + 1]));
            prop_assert!(reg.admit(at_limit).is_ok());
            { let __pa = matches!(
                reg.admit(over_limit),
                Err(NumericRegistryError::Numeric(_))
            ); prop_assert!(__pa); };
        }
    }

    #[test]
    fn prop_resolution_chain_priority_short_circuit_and_quorum_tiebreak_determinism(
        t_low in prop::collection::vec(0u8..120, 1..8),
        t_high in prop::collection::vec(130u8..250, 1..8),
    ) {
        { let __pa = matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };
        let q2 = match QuorumPolicy::new(2) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "quorum 2 error: {e}");
                return Ok(());
            }
        };
        prop_assert_eq!(q2.required(), 2);

        let path = match NamePath::new(["service", "api"], ComparisonProfile::Exact) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "path error: {e}");
                return Ok(());
            }
        };

        // Quorum requiring more upstreams than configured fails.
        { let __pa = matches!(
            resolve_quorum(&path, &[], q2),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };

        let k0 = key_from_u8(20);
        let k1a = key_from_u8(21);
        let k1b = key_from_u8(22);
        let k2 = key_from_u8(23);

        // Upstream 0 has an unauthorized candidate (empty authorized_signers -> skipped).
        let mut s0 = NameCandidateStore::default();
        if let Ok(c) = NameCandidate::sign(path.clone(), b"unauth".to_vec(), "u0", "s", 1, &k0) {
            prop_assert!(s0.insert(c).is_ok());
        }
        let auth0 = BTreeSet::new();

        // Upstream 1 floods t_high with two signers and also asserts t_low once.
        let mut s1 = NameCandidateStore::default();
        let mut auth1 = BTreeSet::new();
        auth1.insert(k1a.verifying_key().to_bytes());
        auth1.insert(k1b.verifying_key().to_bytes());
        if let Ok(c) = NameCandidate::sign(path.clone(), t_high.clone(), "u1", "s", 1, &k1a) {
            prop_assert!(s1.insert(c).is_ok());
        }
        if let Ok(c) = NameCandidate::sign(path.clone(), t_high.clone(), "u1", "s", 2, &k1b) {
            prop_assert!(s1.insert(c).is_ok());
        }
        if let Ok(c) = NameCandidate::sign(path.clone(), t_low.clone(), "u1", "s", 3, &k1a) {
            prop_assert!(s1.insert(c).is_ok());
        }

        // Upstream 2 agrees on both t_low and t_high -> both reach 2-of-3 quorum at earliest index 1.
        // Lexicographic target tie-break must pick t_low (since t_low[0] < 120 < 130 <= t_high[0]).
        let mut s2 = NameCandidateStore::default();
        let mut auth2 = BTreeSet::new();
        auth2.insert(k2.verifying_key().to_bytes());
        if let Ok(c) = NameCandidate::sign(path.clone(), t_high.clone(), "u2", "s", 1, &k2) {
            prop_assert!(s2.insert(c).is_ok());
        }
        if let Ok(c) = NameCandidate::sign(path.clone(), t_low.clone(), "u2", "s", 2, &k2) {
            prop_assert!(s2.insert(c).is_ok());
        }

        let upstreams = [
            UpstreamCandidates {
                authority: "u0",
                store: &s0,
                authorized_signers: &auth0,
            },
            UpstreamCandidates {
                authority: "u1",
                store: &s1,
                authorized_signers: &auth1,
            },
            UpstreamCandidates {
                authority: "u2",
                store: &s2,
                authorized_signers: &auth2,
            },
        ];

        // Priority skips u0 and returns all 3 colliding candidates from u1.
        let prio = resolve_priority(&path, &upstreams);
        prop_assert!(prio.is_ok());
        if let Ok(Some(m)) = prio {
            prop_assert_eq!(m.authority, "u1");
            prop_assert_eq!(m.candidates.len(), 3);
        } else {
            prop_assert!(false, "expected priority match from u1");
        }

        // Quorum tie-break picks t_low over t_high despite u1 flooding t_high.
        let quorum = resolve_quorum(&path, &upstreams, q2);
        prop_assert!(quorum.is_ok());
        if let Ok(Some(qm)) = quorum {
            prop_assert_eq!(qm.target, t_low);
            prop_assert_eq!(
                qm.agreeing_authorities,
                vec![String::from("u1"), String::from("u2")]
            );
            prop_assert_eq!(qm.candidates.len(), 2);
        } else {
            prop_assert!(false, "expected quorum match on t_low");
        }
    }

    #[test]
    fn prop_end_to_end_numeric_key_routed_through_name_candidates_and_quorum(
        val in any::<i64>(),
        seed_a in 30u8..80,
        seed_b in 81u8..130,
    ) {
        let reg = NumericRegistry::new(NumericNamespacePolicy::ordered());
        let admitted = match reg.admit(NumericValue::integer(BigInt::from_i64(val))) {
            Ok(k) => k,
            Err(e) => {
                prop_assert!(false, "admit error: {e}");
                return Ok(());
            }
        };
        let target = format!("num:{:?}", admitted.value()).into_bytes();

        let path = match NamePath::new(["registry", "slot"], ComparisonProfile::NfkcCaseFold) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "path error: {e}");
                return Ok(());
            }
        };
        let query = match NamePath::new(["REGISTRY", "SLOT"], ComparisonProfile::NfkcCaseFold) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "query error: {e}");
                return Ok(());
            }
        };

        let ka = key_from_u8(seed_a);
        let kb = key_from_u8(seed_b);

        let mut sa = NameCandidateStore::default();
        let mut sb = NameCandidateStore::default();
        let mut autha = BTreeSet::new();
        let mut authb = BTreeSet::new();
        autha.insert(ka.verifying_key().to_bytes());
        authb.insert(kb.verifying_key().to_bytes());

        if let Ok(ca) = NameCandidate::sign(path.clone(), target.clone(), "node-a", "global", 1, &ka) {
            prop_assert!(sa.insert(ca).is_ok());
        }
        if let Ok(cb) = NameCandidate::sign(path, target.clone(), "node-b", "global", 2, &kb) {
            prop_assert!(sb.insert(cb).is_ok());
        }

        let upstreams = [
            UpstreamCandidates {
                authority: "node-a",
                store: &sa,
                authorized_signers: &autha,
            },
            UpstreamCandidates {
                authority: "node-b",
                store: &sb,
                authorized_signers: &authb,
            },
        ];

        let q2 = match QuorumPolicy::new(2) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "quorum error: {e}");
                return Ok(());
            }
        };

        let prio = resolve_priority(&query, &upstreams);
        let quorum = resolve_quorum(&query, &upstreams, q2);
        prop_assert!(prio.is_ok());
        prop_assert!(quorum.is_ok());
        if let (Ok(Some(pm)), Ok(Some(qm))) = (prio, quorum) {
            prop_assert_eq!(pm.authority, "node-a");
            prop_assert_eq!(pm.candidates.len(), 1);
            prop_assert_eq!(pm.candidates[0].target(), target.as_slice());
            prop_assert_eq!(qm.target, target);
            prop_assert_eq!(
                qm.agreeing_authorities,
                vec![String::from("node-a"), String::from("node-b")]
            );
        } else {
            prop_assert!(false, "expected both priority and quorum matches");
        }
    }
}
