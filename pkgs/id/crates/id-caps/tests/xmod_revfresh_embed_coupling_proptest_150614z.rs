//! Cross-module property-based tests for `revocation_freshness` x `embed_coupling`.
//!
//! Covers:
//! - `FreshnessContract::stricter_of` semilattice laws (commutativity, idempotence,
//!   monotonic tightening) and `ContractConflict` on incomparable frontier kinds.
//! - `decide` / `NamespaceContracts` temporal (`NeverConfirmed`, `Stale`,
//!   `ConfirmedInFuture`) and frontier (`Behind`, `Diverged`) precedence boundaries.
//! - `embed_coupling::evaluate_embed` viewport-only vs data-coupled disclosure,
//!   exfiltration warnings on `L5FetchImpure` egress, and fail-closed admission for
//!   unannotated providers and uncertified scans.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
};
use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn rel_frontier(rev_cp: u64, role_cp: u64) -> Frontier {
    Frontier::from_inputs(vec![
        (InputId::new("revocations"), InputFrontier::relation(rev_cp)),
        (InputId::new("roles"), InputFrontier::relation(role_cp)),
    ])
}

proptest! {
    #[test]
    fn prop_freshness_contract_stricter_of_semilattice(
        age_a in prop::option::of(0u64..=10_000u64),
        age_b in prop::option::of(0u64..=10_000u64),
        rev_a in 0u64..=1_000u64,
        rev_b in 0u64..=1_000u64,
        role_a in 0u64..=1_000u64,
        role_b in 0u64..=1_000u64,
    ) {
        let mut ca = FreshnessContract::at_least(rel_frontier(rev_a, role_a));
        if let Some(a) = age_a {
            ca = ca.with_max_age(a);
        }
        let mut cb = FreshnessContract::at_least(rel_frontier(rev_b, role_b));
        if let Some(b) = age_b {
            cb = cb.with_max_age(b);
        }

        // Idempotence and commutativity.
        prop_assert_eq!(ca.stricter_of(&ca), Ok(ca.clone()));
        let ab = ca.stricter_of(&cb).expect("compatible relation frontiers join");
        let ba = cb.stricter_of(&ca).expect("compatible relation frontiers join");
        prop_assert_eq!(&ab, &ba);

        // Max age takes the smaller bound.
        let expected_age = match (age_a, age_b) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        prop_assert_eq!(ab.max_age_secs(), expected_age);

        // Joined frontier takes component-wise max checkpoints.
        let req = ab.required().expect("required frontier present");
        prop_assert_eq!(
            req.get(&InputId::new("revocations")),
            Some(&InputFrontier::relation(rev_a.max(rev_b)))
        );
        prop_assert_eq!(
            req.get(&InputId::new("roles")),
            Some(&InputFrontier::relation(role_a.max(role_b)))
        );
    }

    #[test]
    fn prop_revocation_freshness_decide_temporal_and_frontier_boundaries(
        ns in "[a-z][a-z0-9_-]{1,16}",
        req_cp in 1u64..=500u64,
        have_cp in 0u64..=1_000u64,
        confirmed_at in 100u64..=10_000u64,
        now in 0u64..=20_000u64,
        max_age in 0u64..=5_000u64,
    ) {
        let req = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(req_cp),
        )]);
        let have = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(have_cp),
        )]);
        let pos = PolicyPosition::confirmed(have.clone(), confirmed_at);

        // serve_and_name never refuses, regardless of frontier or clock skew.
        let s_decision = decide(&ns, &FreshnessContract::serve_and_name(), &pos, now);
        prop_assert!(s_decision.is_served());
        let read_pos = s_decision.position().expect("served position");
        prop_assert_eq!(&read_pos.namespace, &ns);
        prop_assert_eq!(read_pos.contract, "serve-and-name");

        // Fail-closed combined contract checks frontier first, then temporal freshness.
        let mut contracts = NamespaceContracts::new();
        contracts.declare(&ns, FreshnessContract::at_least(req).with_max_age(max_age));
        let d = contracts.decide(&ns, &pos, now);

        if have_cp < req_cp {
            prop_assert!(d.is_refused());
            let r = d.refusal().expect("refusal");
            prop_assert!(r.is_frontier_mismatch());
            prop_assert_eq!(r.code(), "policy_view_behind_required");
        } else if confirmed_at > now {
            prop_assert!(d.is_refused());
            let r = d.refusal().expect("refusal");
            prop_assert!(r.is_temporal());
            prop_assert_eq!(r.code(), "policy_view_confirmed_in_future");
        } else if now - confirmed_at > max_age {
            prop_assert!(d.is_refused());
            let r = d.refusal().expect("refusal");
            prop_assert!(r.is_temporal());
            prop_assert_eq!(r.code(), "policy_view_stale");
        } else {
            prop_assert!(d.is_served());
            let rp = d.position().expect("served");
            prop_assert_eq!(rp.age_secs, Some(now - confirmed_at));
            prop_assert_eq!(rp.contract, "max-age+at-least");
        }
    }

    #[test]
    fn prop_embed_coupling_disclosure_egress_and_waiver_invariants(
        chan_name in "[a-z][a-z0-9._-]{1,18}",
        dir_idx in 0usize..3usize,
        child_has_egress in any::<bool>(),
        unannotated_name in "custom\\.[a-z]{3,10}",
        waive_unannotated in any::<bool>(),
        host_certified in any::<bool>(),
    ) {
        let dir = match dir_idx {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Both,
        };

        let mut host_names = BTreeSet::from(["time.now".to_owned()]);
        host_names.insert(unannotated_name.clone());
        let mut host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_names);
        host.certified = host_certified;

        let mut child_names = BTreeSet::from(["world.info".to_owned()]);
        if child_has_egress {
            child_names.insert("http.fetch".to_owned());
        }
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let channels = vec![EmbedChannel::new(&chan_name, dir)];
        let waived = if waive_unannotated {
            BTreeSet::from([unannotated_name.clone()])
        } else {
            BTreeSet::new()
        };

        let eval = evaluate_embed(&host, &child, &channels, &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
        prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }));
        prop_assert!(eval.unannotated.contains(&unannotated_name));

        // Unannotated provider keeps envelope at fail-closed top even when waived.
        prop_assert_eq!(eval.envelope_level, PurityLevel::UnscopedImpure);

        // Exfiltration warnings fire iff host data reaches a child with >= L5FetchImpure egress.
        if dir.carries_host_data() && child_has_egress {
            prop_assert!(eval.exfiltration_warnings.iter().any(|w| {
                w.channel == chan_name && w.egress_capabilities.contains("http.fetch")
            }));
        } else {
            prop_assert!(eval.exfiltration_warnings.is_empty());
        }

        // Admission requires both certified scans AND waiver of every unannotated name.
        prop_assert_eq!(eval.admitted(), host_certified && waive_unannotated);
        if !host_certified {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            }));
        }
        if !waive_unannotated {
            prop_assert!(eval.refusals.iter().any(|r| matches!(
                r,
                EmbedRefusal::UnannotatedProviders { names } if names.contains(&unannotated_name)
            )));
        }
    }
}

#[test]
fn contract_conflict_and_diverged_and_viewport_only_separation() {
    let rel_c = FreshnessContract::at_least(Frontier::from_inputs(vec![(
        InputId::new("revocations"),
        InputFrontier::relation(5),
    )]));
    let list_c = FreshnessContract::at_least(Frontier::from_inputs(vec![(
        InputId::new("revocations"),
        InputFrontier::list(5, 1),
    )]));
    assert_eq!(
        rel_c.stricter_of(&list_c),
        Err(ContractConflict {
            input: InputId::new("revocations")
        })
    );

    let list_pos = PolicyPosition::confirmed(
        Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::list(5, 1),
        )]),
        100,
    );
    assert_eq!(
        decide("vault", &rel_c, &list_pos, 100),
        FreshnessDecision::Refuse(FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("revocations")],
        })
    );

    let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::from(["time.now".to_owned()]));
    let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::from(["world.info".to_owned()]));
    let eval = evaluate_embed(&host, &child, &[], &BTreeSet::new(), &PROVIDER_REGISTRY);
    assert_eq!(eval.kind, EmbedKind::ViewportOnly);
    assert!(matches!(eval.disclosure, EmbedDisclosure::Separate { .. }));
    assert!(eval.admitted());
    assert!(eval.exfiltration_warnings.is_empty());
}
