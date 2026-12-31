//! Property-based tests for `admission_lock` and `revocation_freshness`
//! (Run 123202z, Refs #4403, Refs #25105).

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn to_hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let hi = b >> 4;
        let lo = b & 0x0f;
        out.push(char::from(if hi < 10 { b'0' + hi } else { b'a' + (hi - 10) }));
        out.push(char::from(if lo < 10 { b'0' + lo } else { b'a' + (lo - 10) }));
    }
    out
}

fn to_hex_upper(bytes: &[u8; 32]) -> String {
    to_hex_lower(bytes).to_ascii_uppercase()
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

proptest! {
    #[test]
    fn decode_key_hex_roundtrip_case_insensitive_and_rejects_bad(
        bytes in any::<[u8; 32]>(),
        bad_len in 0usize..=63,
    ) {
        let lower = to_hex_lower(&bytes);
        let upper = to_hex_upper(&bytes);
        prop_assert_eq!(decode_key_hex(&lower), Some(bytes));
        prop_assert_eq!(decode_key_hex(&upper), Some(bytes));

        let short = &lower[..bad_len];
        prop_assert_eq!(decode_key_hex(short), None);

        let mut non_hex = lower;
        non_hex.pop();
        non_hex.push('z');
        prop_assert_eq!(decode_key_hex(&non_hex), None);
    }

    #[test]
    fn admission_lock_boolean_algebra_and_negation_guards(
        agent in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        verb in verb_strategy(),
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
    ) {
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));

        let mut facts = AdmissionFacts {
            agent,
            ..AdmissionFacts::default()
        };
        if has_role {
            facts.roles.insert("moderator".to_owned());
        }
        if has_tag {
            facts.tags.insert("muted".to_owned());
        }

        // Empty AllOf is vacuously true; empty AnyOf is vacuously false.
        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let role_expr = LockExpr::Role("moderator".to_owned());
        let not_role = LockExpr::Not(Box::new(role_expr.clone()));
        prop_assert_eq!(
            evaluate(&not_role, &facts, &NoLocks).admitted,
            !evaluate(&role_expr, &facts, &NoLocks).admitted
        );
        prop_assert!(validate_lock(&not_role).is_ok());

        // Negating presented facts (Key, Member, Scope) must fail closed.
        let key_hex = to_hex_lower(&other_key);
        let neg_key = LockExpr::Not(Box::new(LockExpr::Key(key_hex.clone())));
        let neg_member = LockExpr::Not(Box::new(LockExpr::Member(key_hex)));
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(validate_lock(&neg_key), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(validate_lock(&neg_member), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));
        prop_assert!(scope_by_name("join").is_some());
        prop_assert!(scope_by_name("nonexistent").is_none());
    }

    #[test]
    fn admission_lock_depth_node_and_cycle_bounds(
        extra_depth in 1usize..=4,
        extra_nodes in 1usize..=10,
    ) {
        // Depth > MAX_LOCK_DEPTH fails with TooDeep.
        let mut deep = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH + extra_depth) {
            deep = LockExpr::Not(Box::new(deep));
        }
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));
        prop_assert_eq!(validate_stored_lock(&deep), Err(LockError::TooDeep));

        // Node count > MAX_LOCK_NODES fails with TooManyNodes.
        let wide = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES + extra_nodes]);
        prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));

        // Self-reference cycle fails with LockError::Cycle.
        let self_ref = LockRef {
            domain: "plaza".to_owned(),
            verb: Verb::Enter,
        };
        let cyclic = LockExpr::Lock(self_ref.clone());
        prop_assert_eq!(
            validate_references(&self_ref, &cyclic, &NoLocks),
            Err(LockError::Cycle(self_ref))
        );

        // Indirect chain exceeding MAX_INDIRECT_HOPS fails with TooManyHops.
        let mut resolver = BTreeMap::new();
        for i in 1..=(MAX_INDIRECT_HOPS + 1) {
            resolver.insert(
                LockRef {
                    domain: format!("d{i}"),
                    verb: Verb::Enter,
                },
                LockExpr::Lock(LockRef {
                    domain: format!("d{}", i + 1),
                    verb: Verb::Enter,
                }),
            );
        }
        let start = LockRef {
            domain: "d0".to_owned(),
            verb: Verb::Enter,
        };
        let first_hop = LockExpr::Lock(LockRef {
            domain: "d1".to_owned(),
            verb: Verb::Enter,
        });
        prop_assert_eq!(
            validate_references(&start, &first_hop, &resolver),
            Err(LockError::TooManyHops)
        );
    }

    #[test]
    fn revocation_freshness_contract_stricter_of_lattice_properties(
        age_a in 0u64..=1_000,
        age_b in 0u64..=1_000,
        cp_a in 0u64..=500,
        cp_b in 0u64..=500,
    ) {
        let fa = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(cp_a),
        )]);
        let fb = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(cp_b),
        )]);

        let ca = FreshnessContract::max_age(age_a).with_required(fa);
        let cb = FreshnessContract::max_age(age_b).with_required(fb);

        prop_assert_eq!(ca.label(), "max-age+at-least");
        prop_assert!(ca.is_fail_closed());

        let Ok(ab) = ca.stricter_of(&cb) else {
            return Err(TestCaseError::fail("relation frontiers must be comparable"));
        };
        let Ok(ba) = cb.stricter_of(&ca) else {
            return Err(TestCaseError::fail("relation frontiers must be comparable"));
        };
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(ab.max_age_secs(), Some(age_a.min(age_b)));

        let Ok(aa) = ca.stricter_of(&ca) else {
            return Err(TestCaseError::fail("idempotent stricter_of must succeed"));
        };
        prop_assert_eq!(aa, ca);

        // Incomparable list frontiers must conflict.
        let l1 = Frontier::from_inputs(vec![(
            InputId::new("lists"),
            InputFrontier::list(10, 2),
        )]);
        let l2 = Frontier::from_inputs(vec![(
            InputId::new("lists"),
            InputFrontier::list(5, 8),
        )]);
        let conflict = FreshnessContract::at_least(l1)
            .stricter_of(&FreshnessContract::at_least(l2));
        prop_assert_eq!(
            conflict,
            Err(ContractConflict {
                input: InputId::new("lists"),
            })
        );
    }

    #[test]
    fn revocation_freshness_decide_temporal_and_frontier_precedence(
        need_cp in 1u64..=100,
        have_cp in 0u64..=150,
        max_age in 0u64..=300,
        confirmed_at in 0u64..=1_000,
        now in 0u64..=1_000,
    ) {
        let req = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(need_cp),
        )]);
        let have = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(have_cp),
        )]);

        // Serve-and-name never refuses.
        let pos_unconf = PolicyPosition::unconfirmed(have.clone());
        let pos_conf = PolicyPosition::confirmed(have, confirmed_at);
        prop_assert!(decide("ns", &FreshnessContract::serve_and_name(), &pos_unconf, now).is_served());
        prop_assert!(decide("ns", &FreshnessContract::serve_and_name(), &pos_conf, now).is_served());

        // Combined contract checks required frontier BEFORE temporal checks.
        let combined = FreshnessContract::max_age(max_age).with_required(req);
        let decision = decide("ns", &combined, &pos_conf, now);

        if have_cp < need_cp {
            prop_assert!(matches!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::Behind { .. })
            ));
        } else if confirmed_at > now {
            prop_assert_eq!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                    confirmed_at,
                    now,
                })
            );
        } else if now - confirmed_at > max_age {
            prop_assert_eq!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                    age_secs: now - confirmed_at,
                    max_age_secs: max_age,
                })
            );
        } else {
            prop_assert!(decision.is_served());
        }

        // Unconfirmed view under met frontier fails with NeverConfirmed.
        if have_cp >= need_cp {
            prop_assert_eq!(
                decide("ns", &combined, &pos_unconf, now),
                FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
            );
        }
    }
}

#[test]
fn parse_lock_doc_rejects_oversized_and_namespace_contracts_roundtrip() {
    let oversized = "a".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));

    let mut contracts = NamespaceContracts::new();
    assert_eq!(contracts.declared_count(), 0);
    assert!(!contracts.is_declared("vault"));
    contracts.declare("vault", FreshnessContract::max_age(30));
    assert_eq!(contracts.declared_count(), 1);
    assert!(contracts.is_declared("vault"));
    assert_eq!(contracts.contract_for("vault").max_age_secs(), Some(30));
    assert!(contracts.undeclare("vault").is_some());
    assert_eq!(contracts.declared_count(), 0);
}
