//! Property-based tests for `id_caps::revocation_freshness` contract
//! composition, conflict detection, age/clock-skew boundaries, and
//! frontier-before-age refusal precedence.

use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn rel_frontier(rev_seq: u64, role_seq: u64) -> Frontier {
    Frontier::from_inputs(vec![
        (
            InputId::new("revocations"),
            InputFrontier::relation(rev_seq),
        ),
        (InputId::new("roles"), InputFrontier::relation(role_seq)),
    ])
}

fn arb_contract() -> impl Strategy<Value = FreshnessContract> {
    (
        prop::option::of(0u64..=86_400u64),
        prop::option::of((0u64..=500u64, 0u64..=500u64)),
    )
        .prop_map(|(max_age, req)| {
            let mut c = FreshnessContract::serve_and_name();
            if let Some(secs) = max_age {
                c = c.with_max_age(secs);
            }
            if let Some((r1, r2)) = req {
                c = c.with_required(rel_frontier(r1, r2));
            }
            c
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_stricter_of_forms_commutative_associative_idempotent_semilattice(
        a in arb_contract(),
        b in arb_contract(),
        c in arb_contract(),
    ) {
        let ab = a.stricter_of(&b);
        let ba = b.stricter_of(&a);
        prop_assert!(ab.is_ok());
        prop_assert_eq!(&ab, &ba);

        if let Ok(ab_val) = ab {
            let ab_c = ab_val.stricter_of(&c);
            let bc = b.stricter_of(&c);
            prop_assert!(bc.is_ok());
            if let Ok(bc_val) = bc {
                let a_bc = a.stricter_of(&bc_val);
                prop_assert_eq!(ab_c, a_bc);
            }

            let expected_age = match (a.max_age_secs(), b.max_age_secs()) {
                (Some(x), Some(y)) => Some(x.min(y)),
                (Some(x), None) | (None, Some(x)) => Some(x),
                (None, None) => None,
            };
            prop_assert_eq!(ab_val.max_age_secs(), expected_age);
        }

        prop_assert_eq!(a.stricter_of(&a), Ok(a.clone()));
        let id = FreshnessContract::serve_and_name();
        prop_assert_eq!(a.stricter_of(&id), Ok(a.clone()));
        prop_assert_eq!(id.stricter_of(&a), Ok(a));
    }

    #[test]
    fn prop_stricter_of_detects_incomparable_input_kinds(
        rel_seq in 0u64..=1000u64,
        list_ver in 0u64..=1000u64,
        list_gen in 0u64..=100u64,
    ) {
        let c_rel = FreshnessContract::at_least(Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(rel_seq),
        )]));
        let c_list = FreshnessContract::at_least(Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::list(list_ver, list_gen),
        )]));
        prop_assert_eq!(
            c_rel.stricter_of(&c_list),
            Err(ContractConflict {
                input: InputId::new("revocations"),
            })
        );
    }

    #[test]
    fn prop_decide_enforces_exact_age_and_clock_skew_boundaries(
        max_age in 0u64..=10_000u64,
        confirmed_at in 0u64..=100_000u64,
        now in 0u64..=100_000u64,
    ) {
        let pos = PolicyPosition::confirmed(Frontier::default(), confirmed_at);
        let contract = FreshnessContract::max_age(max_age);
        let decision = decide("ns-age", &contract, &pos, now);

        if confirmed_at > now {
            prop_assert_eq!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                    confirmed_at,
                    now,
                })
            );
            let open = FreshnessContract::serve_and_name();
            match decide("ns-age", &open, &pos, now) {
                FreshnessDecision::Serve(rp) => prop_assert_eq!(rp.age_secs, None),
                FreshnessDecision::Refuse(r) => {
                    prop_assert!(false, "serve_and_name refused future confirmation: {r}");
                }
            }
        } else {
            let age = now - confirmed_at;
            if age > max_age {
                prop_assert_eq!(
                    decision,
                    FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                        age_secs: age,
                        max_age_secs: max_age,
                    })
                );
            } else {
                match decision {
                    FreshnessDecision::Serve(rp) => {
                        prop_assert_eq!(rp.age_secs, Some(age));
                        prop_assert_eq!(rp.confirmed_at, Some(confirmed_at));
                        prop_assert_eq!(rp.contract, contract.label());
                    }
                    FreshnessDecision::Refuse(r) => {
                        prop_assert!(false, "expected Serve within max_age, got {r}");
                    }
                }
            }
        }
    }

    #[test]
    fn prop_decide_checks_required_frontier_before_age_or_clock_skew(
        req_seq in 1u64..=1000u64,
        lag_delta in 1u64..=500u64,
        confirmed_at in 0u64..=10_000u64,
        now in 0u64..=10_000u64,
        max_age in 0u64..=500u64,
    ) {
        let have_seq = req_seq.saturating_sub(lag_delta);
        prop_assume!(have_seq < req_seq);

        let contract = FreshnessContract::max_age(max_age).with_required(Frontier::from_inputs(
            vec![(InputId::new("revocations"), InputFrontier::relation(req_seq))],
        ));
        let pos = PolicyPosition::confirmed(
            Frontier::from_inputs(vec![(
                InputId::new("revocations"),
                InputFrontier::relation(have_seq),
            )]),
            confirmed_at,
        );
        match decide("ns-order", &contract, &pos, now) {
            FreshnessDecision::Refuse(FreshnessRefusal::Behind { missing, lagging }) => {
                prop_assert!(missing.is_empty());
                prop_assert_eq!(lagging, vec![InputId::new("revocations")]);
            }
            other => {
                prop_assert!(false, "expected Behind refusal first, got {other:?}");
            }
        }
    }

    #[test]
    fn prop_namespace_contracts_uses_declared_or_default(
        ns in "[a-z]{2,8}",
        other_ns in "[a-z]{9,14}",
        max_age in 1u64..=3600u64,
    ) {
        let mut reg = NamespaceContracts::with_default(FreshnessContract::serve_and_name());
        let strict = FreshnessContract::max_age(max_age);
        reg.declare(ns.clone(), strict.clone());

        prop_assert_eq!(reg.contract_for(&ns), &strict);
        prop_assert_eq!(reg.contract_for(&other_ns), &FreshnessContract::serve_and_name());

        let unconfirmed = PolicyPosition::unconfirmed(Frontier::default());
        prop_assert_eq!(
            reg.decide(&ns, &unconfirmed, 100),
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );
        prop_assert!(matches!(
            reg.decide(&other_ns, &unconfirmed, 100),
            FreshnessDecision::Serve(_)
        ));
    }
}
