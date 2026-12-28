//! Cross-module property-based tests for `cap_agreement` and `admission_lock`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T01:35:09Z
//! - Timestamp (America/Chicago): 2026-12-26T19:35:09-06:00
//! - Randomization seed: `Gemini|2026-12-27T01:35:09Z|2026-12-26T19:35:09-06:00`
//! - Refs: #4403, #25105

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, NoLocks, Verb, decode_key_hex,
    evaluate, scope_by_name, validate_lock, validate_references,
};
use id_caps::cap_agreement::{
    SessionAgreementError, SessionCapabilityAgreement, SilentNarrowingPolicy, diff_agreements,
    evaluate_approval_policy,
};
use id_caps::cap_expr::{EvalOutcome, NarrowedCapGrant};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn non_empty_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,12}"
}

fn make_satisfied_outcome(caps: &BTreeSet<String>, digest: [u8; 32]) -> EvalOutcome {
    let mut granted = BTreeMap::new();
    for cap in caps {
        granted.insert(
            cap.clone(),
            NarrowedCapGrant {
                cap: cap.clone(),
                params: BTreeMap::new(),
            },
        );
    }
    EvalOutcome::Satisfied {
        granted,
        optional_status: Vec::new(),
        agreement_digest: digest,
    }
}

proptest! {
    #[test]
    fn prop_session_agreement_integrity_diff_and_silent_narrowing(
        world_id in non_empty_id_strategy(),
        release_digest in "[0-9a-f]{16,32}",
        platform in non_empty_id_strategy(),
        base_caps in prop::collection::btree_set("[a-z]{2,6}\\.[a-z]{2,6}", 1..=5),
        extra_cap in "[a-z]{2,6}\\.[a-z]{2,6}",
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        seq in 0u64..=10_000,
    ) {
        let base_outcome = make_satisfied_outcome(&base_caps, digest_a);
        let Ok(base_agr) = SessionCapabilityAgreement::from_outcome(
            world_id.clone(),
            release_digest.clone(),
            platform.clone(),
            &base_outcome,
            Vec::new(),
            None,
            seq,
        ) else {
            prop_assert!(false, "valid satisfied outcome must construct agreement");
            return Ok(());
        };

        // Empty world_id fails closed.
        prop_assert_eq!(
            SessionCapabilityAgreement::from_outcome(
                "   ",
                release_digest.clone(),
                platform.clone(),
                &base_outcome,
                Vec::new(),
                None,
                seq,
            ),
            Err(SessionAgreementError::EmptyField { field: "world_id" })
        );

        // Integrity, hash determinism, and peer symmetry.
        prop_assert!(base_agr.verify_integrity().is_ok());
        prop_assert!(base_agr.matches_peer(&base_agr).is_ok());
        prop_assert_eq!(base_agr.agreement_hash_hex().len(), 64);

        let self_diff = diff_agreements(&base_agr, &base_agr, None);
        prop_assert!(self_diff.is_equivalent());
        prop_assert!(!self_diff.has_widening());
        prop_assert!(!self_diff.has_narrowing());
        prop_assert!(self_diff.is_strictly_narrower_or_equal());

        let policy = SilentNarrowingPolicy::default();
        let self_decision = evaluate_approval_policy(&base_agr, &base_agr, None, None, None, &policy);
        prop_assert!(self_decision.is_auto_approved());

        // Narrowing (dropping one granted cap) must auto-approve; widening (adding a cap) must not.
        if base_caps.len() >= 2 {
            let mut narrower = base_caps.clone();
            if let Some(first) = base_caps.iter().next().cloned() {
                narrower.remove(&first);
            }
            let narrow_outcome = make_satisfied_outcome(&narrower, digest_b);
            if let Ok(narrow_agr) = SessionCapabilityAgreement::from_outcome(
                world_id.clone(),
                release_digest.clone(),
                platform.clone(),
                &narrow_outcome,
                Vec::new(),
                None,
                seq + 1,
            ) {
                let d = diff_agreements(&base_agr, &narrow_agr, None);
                prop_assert!(d.has_narrowing());
                prop_assert!(!d.has_widening());
                prop_assert!(d.is_strictly_narrower_or_equal());
                let dec = evaluate_approval_policy(&base_agr, &narrow_agr, None, None, None, &policy);
                prop_assert!(dec.is_auto_approved());
            }
        }

        if !base_caps.contains(&extra_cap) {
            let mut wider = base_caps;
            wider.insert(extra_cap);
            let wide_outcome = make_satisfied_outcome(&wider, digest_b);
            if let Ok(wide_agr) = SessionCapabilityAgreement::from_outcome(
                world_id,
                release_digest,
                platform,
                &wide_outcome,
                Vec::new(),
                None,
                seq + 2,
            ) {
                let d = diff_agreements(&base_agr, &wide_agr, None);
                prop_assert!(d.has_widening());
                prop_assert!(!d.is_strictly_narrower_or_equal());
                let dec = evaluate_approval_policy(&base_agr, &wide_agr, None, None, None, &policy);
                prop_assert!(!dec.is_auto_approved());
            }
        }
    }

    #[test]
    fn prop_admission_lock_boolean_algebra_and_verb_scope_roundtrip(
        verb_idx in 0..Verb::ALL.len(),
        agent_bytes in any::<[u8; 32]>(),
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
        scope_bits in 0u8..=0b0111_1111,
    ) {
        let verb = Verb::ALL[verb_idx];
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        let scope = verb.scope();
        let scope_name = scope.names().next().unwrap_or("join");
        prop_assert_eq!(scope_by_name(scope_name), Some(scope));

        let hex_key: String = agent_bytes.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert_eq!(decode_key_hex(&hex_key), Some(agent_bytes));
        prop_assert_eq!(decode_key_hex("not-hex"), None);

        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert("builder".to_owned());
        }
        let mut tags = BTreeSet::new();
        if has_tag {
            tags.insert("muted".to_owned());
        }
        let held_scopes = WorldScopes::from_bits(scope_bits).unwrap_or(WorldScopes::EMPTY);
        let facts = AdmissionFacts {
            agent: agent_bytes,
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: Some(held_scopes),
        };

        let expr = LockExpr::AllOf(vec![
            LockExpr::Role("builder".to_owned()),
            LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
            LockExpr::Scope(scope_name.to_owned()),
        ]);
        prop_assert!(validate_lock(&expr).is_ok());

        let decision = evaluate(&expr, &facts, &NoLocks);
        let expected = has_role && !has_tag && held_scopes.contains(scope);
        prop_assert_eq!(decision.admitted, expected);

        // Negating Scope is forbidden by validate_lock.
        let bad_not_scope = LockExpr::Not(Box::new(LockExpr::Scope(scope_name.to_owned())));
        prop_assert!(validate_lock(&bad_not_scope).is_err());
    }

    #[test]
    fn prop_admission_lock_indirect_hop_limit_and_cycle_rejection(
        chain_len in 1usize..=(MAX_INDIRECT_HOPS + 2),
        verb_idx in 0..Verb::ALL.len(),
    ) {
        let verb = Verb::ALL[verb_idx];
        let mut map: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for i in 0..chain_len {
            let cur = LockRef {
                domain: format!("room:d{i}"),
                verb,
            };
            let expr = if i + 1 < chain_len {
                LockExpr::Lock(LockRef {
                    domain: format!("room:d{}", i + 1),
                    verb,
                })
            } else {
                LockExpr::Const(true)
            };
            map.insert(cur, expr);
        }

        let root = LockRef {
            domain: "room:d0".to_owned(),
            verb,
        };
        let root_expr = LockExpr::Lock(root.clone());
        // `at` is the lock the expression is being saved as; the chain
        // lives in the resolver map, so the admission expression is
        // saved under a fresh ref outside the chain.
        let saving = LockRef {
            domain: "room:admission".to_owned(),
            verb,
        };
        let ref_check = validate_references(&saving, &root_expr, &map);
        let facts = AdmissionFacts {
            agent: [0u8; 32],
            keys: BTreeSet::new(),
            roles: BTreeSet::new(),
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: None,
        };
        let decision = evaluate(&root_expr, &facts, &map);

        if chain_len <= MAX_INDIRECT_HOPS {
            prop_assert!(ref_check.is_ok());
            prop_assert!(decision.admitted);
        } else {
            prop_assert_eq!(ref_check, Err(LockError::TooManyHops));
            prop_assert!(!decision.admitted);
        }
    }
}
