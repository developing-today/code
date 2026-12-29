//! Cross-module property-based tests for `lease_policy`, `query_ceiling`, and
//! `account_quota` invariants (`Refs #20785`, `Refs #4403`).

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, FUEL_RATE_WINDOW, FuelRateBudget,
};
use id_caps::lease_policy::{
    DomainLeasePolicy, LeasePolicyError, LeasePolicyTable, MAX_POLICY_BATCH_SIZE,
    MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS, OwnershipScope, PolicyViolation,
};
use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::jini_lease::LeaseDomain;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn arb_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::LocalOwner),
        Just(OwnershipScope::LocalPetname),
        Just(OwnershipScope::DelegatedCapability),
        Just(OwnershipScope::GrantHold),
        Just(OwnershipScope::WorldSession),
        Just(OwnershipScope::WriteEpoch),
        Just(OwnershipScope::NamespaceRegistration),
    ]
}

fn arb_lease_eligible_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::DelegatedCapability),
        Just(OwnershipScope::GrantHold),
        Just(OwnershipScope::WorldSession),
        Just(OwnershipScope::WriteEpoch),
        Just(OwnershipScope::NamespaceRegistration),
    ]
}

fn arb_lease_domain() -> impl Strategy<Value = LeaseDomain> {
    prop_oneof![
        Just(LeaseDomain::Capability),
        Just(LeaseDomain::GrantHold),
        Just(LeaseDomain::WorldSession),
        Just(LeaseDomain::WriteEpoch),
        Just(LeaseDomain::NamespaceReg),
    ]
}

fn graph_id(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn frontier_for(input_name: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input_name), InputFrontier::list(head_seq, 0))])
}

fn query_for_graph(n: u8) -> Option<Query> {
    let s_var = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph_id(n)),
            subject: Some(TermPattern::Var(s_var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s_var],
        limit: None,
        cursor: None,
    })
}

fn snapshot_for_graph(n: u8) -> Snapshot {
    let record = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]));
    let triple = Triple::new(
        Term::typed(1, vec![n]),
        Term::typed(2, vec![n.wrapping_add(1)]),
        Term::typed(3, vec![n.wrapping_add(2)]),
    );
    Snapshot::new(vec![StoredAssertion {
        record,
        index: 0,
        graph: graph_id(n),
        triple,
        source_record: None,
    }])
}

proptest! {
    #[test]
    fn prop_ownership_scope_bijection_and_local_fail_closed(
        scope in arb_scope(),
        req_ttl in prop::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in 0_usize..=2_048_usize,
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert_eq!(scope.is_local_non_expiring(), !scope.is_lease_eligible());
        prop_assert_eq!(scope.lease_domain().is_some(), scope.is_lease_eligible());
        prop_assert!(!scope.as_str().is_empty());

        if let Some(domain) = scope.lease_domain() {
            prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
            prop_assert_eq!(scope.require_lease_domain(), Ok(domain));
            prop_assert!(table.policy_for_scope(scope).is_ok());
        } else {
            let expected_err = LeasePolicyError::LocalOwnershipCannotExpire { scope };
            prop_assert_eq!(scope.require_lease_domain(), Err(expected_err.clone()));
            prop_assert_eq!(table.policy_for_scope(scope), Err(expected_err.clone()));
            prop_assert_eq!(
                table.validate_batch_size(scope, batch_len),
                Err(expected_err.clone()),
            );
            prop_assert_eq!(
                table.negotiate_for_scope(scope, req_ttl, renewable),
                Err(expected_err),
            );
        }
    }

    #[test]
    fn prop_lease_negotiation_bounds_clamping_and_renewal_window(
        scope in arb_lease_eligible_scope(),
        req_ttl in prop::option::of(any::<u64>()),
        renewable in any::<bool>(),
        remaining_ms in any::<u64>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("lease-eligible scope must map to a domain"));
        };
        let policy = table.policy_for_domain(domain);

        prop_assert_eq!(
            policy.is_within_renewal_window(remaining_ms),
            remaining_ms <= policy.min_renewal_margin_ms,
        );

        let result = table.negotiate_for_scope(scope, req_ttl, renewable);
        match req_ttl {
            None => {
                let Ok(terms) = result else {
                    return Err(TestCaseError::fail("default negotiation must succeed"));
                };
                prop_assert_eq!(terms.scope, scope);
                prop_assert_eq!(terms.domain, domain);
                prop_assert_eq!(terms.granted_ttl_ms, policy.default_ttl_ms);
                prop_assert_eq!(terms.renewable, renewable);
                prop_assert_eq!(
                    terms.max_renew_ttl_ms,
                    if renewable { policy.max_ttl_ms } else { 0 },
                );
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    policy.recommended_renew_after_ms(terms.granted_ttl_ms),
                );
            }
            Some(0) => {
                prop_assert_eq!(result, Err(LeasePolicyError::ZeroRequestedTtl));
            }
            Some(req) if req < policy.min_ttl_ms => {
                prop_assert_eq!(
                    result,
                    Err(LeasePolicyError::RequestedTtlBelowMin {
                        domain,
                        requested_ttl_ms: req,
                        min_ttl_ms: policy.min_ttl_ms,
                    }),
                );
            }
            Some(req) => {
                let Ok(terms) = result else {
                    return Err(TestCaseError::fail("in-range or above-max negotiation must clamp"));
                };
                let expected = req.min(policy.max_ttl_ms);
                prop_assert_eq!(terms.granted_ttl_ms, expected);
                prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    expected.saturating_sub(policy.min_renewal_margin_ms),
                );
            }
        }
    }

    #[test]
    fn prop_domain_lease_policy_validation_and_json_roundtrip(
        domain in arb_lease_domain(),
        margin in 1_u64..=10_000_u64,
        min_extra in 1_u64..=10_000_u64,
        def_extra in 0_u64..=100_000_u64,
        max_extra in 0_u64..=100_000_u64,
        depth in 0_u8..=MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
        batch_size in 1_usize..=MAX_POLICY_BATCH_SIZE,
    ) {
        let min_ttl_ms = margin + min_extra;
        let default_ttl_ms = min_ttl_ms + def_extra;
        let max_ttl_ms = (default_ttl_ms + max_extra).min(MAX_POLICY_TTL_MS);
        let default_ttl_ms = default_ttl_ms.min(max_ttl_ms);
        let min_ttl_ms = min_ttl_ms.min(default_ttl_ms);

        let policy = DomainLeasePolicy {
            min_ttl_ms,
            default_ttl_ms,
            max_ttl_ms,
            min_renewal_margin_ms: margin,
            max_renewal_delegation_depth: depth,
            max_batch_size: batch_size,
        };

        prop_assert_eq!(policy.validate(domain), Ok(()));
        prop_assert_eq!(policy.allows_renewal_delegation(), depth > 0);

        let mut table = LeasePolicyTable::default_policy();
        prop_assert_eq!(table.set_domain_policy(domain, policy), Ok(()));
        prop_assert_eq!(*table.policy_for_domain(domain), policy);
        prop_assert_eq!(table.validate(), Ok(()));

        let Ok(json) = serde_json::to_string(&policy) else {
            return Err(TestCaseError::fail("policy serialization must succeed"));
        };
        let Ok(decoded) = serde_json::from_str::<DomainLeasePolicy>(&json) else {
            return Err(TestCaseError::fail("policy deserialization must succeed"));
        };
        prop_assert_eq!(decoded, policy);

        let mut bad_zero_min = policy;
        bad_zero_min.min_ttl_ms = 0;
        prop_assert_eq!(
            bad_zero_min.validate(domain),
            Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::ZeroMinTtl,
            }),
        );

        let mut bad_batch = policy;
        bad_batch.max_batch_size = MAX_POLICY_BATCH_SIZE + 1;
        prop_assert_eq!(
            bad_batch.validate(domain),
            Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::BatchSizeExceedsCeiling {
                    max_batch_size: MAX_POLICY_BATCH_SIZE + 1,
                    ceiling: MAX_POLICY_BATCH_SIZE,
                },
            }),
        );
    }

    #[test]
    fn prop_lease_batch_size_boundaries(
        scope in arb_lease_eligible_scope(),
        batch_len in 0_usize..=512_usize,
    ) {
        let table = LeasePolicyTable::default_policy();
        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("lease-eligible scope must map to a domain"));
        };
        let max_batch_size = table.policy_for_domain(domain).max_batch_size;
        let res = table.validate_batch_size(scope, batch_len);
        if batch_len >= 1 && batch_len <= max_batch_size {
            prop_assert_eq!(res, Ok(()));
        } else {
            prop_assert_eq!(
                res,
                Err(LeasePolicyError::BatchSizeOutOfBounds {
                    domain,
                    batch_len,
                    max_batch_size,
                }),
            );
        }
    }

    #[test]
    fn prop_ceiling_query_cap_expiry_ttl_and_admits(
        g in 1_u8..=250_u8,
        ceiling_seq in any::<u64>(),
        snap_seq in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let Some(query) = query_for_graph(g) else {
            return Err(TestCaseError::fail("valid variable name"));
        };
        let Some(other_query) = query_for_graph(g.wrapping_add(1)) else {
            return Err(TestCaseError::fail("valid variable name"));
        };
        let cap = CeilingQueryCap::issue(graph_id(g), &query, frontier_for("feed", ceiling_seq), expires_at);

        prop_assert!(cap.matches_query(&query));
        prop_assert!(!cap.matches_query(&other_query));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        prop_assert_eq!(cap.remaining_ttl_secs(now) == 0, cap.is_expired(now));
        prop_assert_eq!(cap.admits(&frontier_for("feed", snap_seq)), snap_seq <= ceiling_seq);
        prop_assert!(!cap.admits(&frontier_for("other_feed", snap_seq)));
    }

    #[test]
    fn prop_ceiling_query_cap_attenuation_monotonicity_and_refusals(
        g in 1_u8..=250_u8,
        orig_seq in any::<u64>(),
        new_seq in any::<u64>(),
        probe_seq in any::<u64>(),
        orig_exp in any::<u64>(),
        new_exp in any::<u64>(),
    ) {
        let Some(query) = query_for_graph(g) else {
            return Err(TestCaseError::fail("valid variable name"));
        };
        let cap = CeilingQueryCap::issue(graph_id(g), &query, frontier_for("feed", orig_seq), orig_exp);
        let res = cap.attenuate(new_exp, frontier_for("feed", new_seq));

        if new_exp > orig_exp {
            prop_assert_eq!(
                res.clone(),
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: orig_exp,
                    requested: new_exp,
                }),
            );
            if let Err(err) = res {
                prop_assert_eq!(err.code(), "cap_later_expiry");
            }
        } else if new_seq > orig_seq {
            prop_assert_eq!(res.clone(), Err(CeilingAttenuateError::RaisedCeiling));
            if let Err(err) = res {
                prop_assert_eq!(err.code(), "cap_raised_ceiling");
            }
        } else {
            let Ok(attenuated) = res else {
                return Err(TestCaseError::fail("valid narrowing attenuation must succeed"));
            };
            prop_assert_eq!(attenuated.graph, cap.graph);
            prop_assert_eq!(attenuated.query_digest, cap.query_digest);
            prop_assert_eq!(attenuated.expires_at, new_exp);
            let probe = frontier_for("feed", probe_seq);
            if attenuated.admits(&probe) {
                prop_assert!(cap.admits(&probe));
            }
        }

        let incomp_exp = orig_exp.min(new_exp);
        let incomp = cap.attenuate(incomp_exp, frontier_for("divergent_feed", new_seq));
        prop_assert_eq!(incomp.clone(), Err(CeilingAttenuateError::IncomparableCeiling));
        if let Err(err) = incomp {
            prop_assert_eq!(err.code(), "cap_incomparable_ceiling");
        }
    }

    #[test]
    fn prop_serve_within_ceiling_precedence_and_boundary_refusals(
        g in 1_u8..=250_u8,
        ceiling_seq in 0_u64..=1_000_u64,
        snap_seq in 0_u64..=2_000_u64,
        expires_at in 1_u64..=10_000_u64,
        now in 0_u64..=20_000_u64,
        wrong_query in any::<bool>(),
        incomparable in any::<bool>(),
    ) {
        let Some(query) = query_for_graph(g) else {
            return Err(TestCaseError::fail("valid variable name"));
        };
        let Some(other_query) = query_for_graph(g.wrapping_add(1)) else {
            return Err(TestCaseError::fail("valid variable name"));
        };
        let cap = CeilingQueryCap::issue(graph_id(g), &query, frontier_for("feed", ceiling_seq), expires_at);
        let snap = snapshot_for_graph(g);
        let presented_query = if wrong_query { &other_query } else { &query };
        let snap_frontier = if incomparable {
            frontier_for("other_feed", snap_seq)
        } else {
            frontier_for("feed", snap_seq)
        };

        let outcome = serve_within_ceiling(&cap, presented_query, &snap, &snap_frontier, &Profile::INITIAL, now);
        if now >= expires_at {
            let err = outcome.err();
            prop_assert_eq!(err, Some(CeilingServeError::Expired));
            if let Some(e) = err {
                prop_assert!(e.is_cap_refusal());
                prop_assert!(!e.is_frontier_refusal());
                prop_assert_eq!(e.class(), "cap_expired");
            }
        } else if wrong_query {
            let err = outcome.err();
            prop_assert_eq!(err, Some(CeilingServeError::DigestMismatch));
            if let Some(e) = err {
                prop_assert!(e.is_cap_refusal());
                prop_assert!(!e.is_frontier_refusal());
                prop_assert_eq!(e.class(), "cap_digest_mismatch");
            }
        } else if incomparable {
            let err = outcome.err();
            prop_assert_eq!(err, Some(CeilingServeError::IncomparableFrontier));
            if let Some(e) = err {
                prop_assert!(e.is_cap_refusal());
                prop_assert!(e.is_frontier_refusal());
                prop_assert_eq!(e.class(), "cap_frontier_incomparable");
            }
        } else if snap_seq > ceiling_seq {
            let err = outcome.err();
            prop_assert_eq!(err, Some(CeilingServeError::AboveCeiling));
            if let Some(e) = err {
                prop_assert!(e.is_cap_refusal());
                prop_assert!(e.is_frontier_refusal());
                prop_assert_eq!(e.class(), "cap_above_freshness_ceiling");
            }
        } else {
            prop_assert!(outcome.is_ok());
        }
    }

    #[test]
    fn prop_account_quotas_validation_and_default(
        max_worlds in 0_u32..=32_u32,
        max_storage_bytes in 0_u64..=4_096_u64,
        max_fuel_per_second in 0_u64..=1_000_000_u64,
    ) {
        let default_q = AccountQuotas::default();
        prop_assert!(default_q.validate().is_ok());
        prop_assert_eq!(
            default_q.fuel_budget().limit_per_second(),
            DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND,
        );

        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let valid = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), valid);
        prop_assert_eq!(quotas.fuel_budget().limit_per_second(), max_fuel_per_second);
    }

    #[test]
    fn prop_fuel_rate_budget_window_conservation_and_refusal_atomicity(
        limit in 1_u64..=10_000_u64,
        ops in prop::collection::vec((0_u64..=1_500_u64, 0_u64..=15_000_u64), 1..=25),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();
        let mut expected_total: u64 = 0;
        let mut expected_refusals: u64 = 0;
        // Model of the production window rule: the window is anchored
        // at the first charge's arrival and rolls when an arrival lands
        // at least FUEL_RATE_WINDOW (1s) after the window started — the
        // roll happens on arrival, before the charge is attempted, so a
        // refusal after a roll legitimately observes the fresh window.
        let mut window_open = false;
        let mut window_elapsed_ms: u64 = 0;

        for (dt_ms, fuel) in ops {
            now += Duration::from_millis(dt_ms);
            let rolled = if window_open {
                window_elapsed_ms += dt_ms;
                window_elapsed_ms >= 1_000
            } else {
                false
            };
            if rolled {
                window_elapsed_ms = 0;
            }
            window_open = true;
            let predicted = budget.would_admit(now, fuel);
            let pre_window_charged = budget.charged_in_window();
            let pre_total = budget.total_charged();

            match budget.try_charge(now, fuel) {
                Ok(()) => {
                    prop_assert!(predicted);
                    expected_total = expected_total.saturating_add(fuel);
                    prop_assert!(budget.charged_in_window() <= limit);
                    prop_assert_eq!(budget.total_charged(), expected_total);
                    prop_assert_eq!(budget.refusal_count(), expected_refusals);
                    prop_assert_eq!(
                        budget.remaining_in_window(),
                        limit.saturating_sub(budget.charged_in_window()),
                    );
                }
                Err(refusal) => {
                    prop_assert!(!predicted);
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(refusal.remaining_in_window(), budget.remaining_in_window());
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                    prop_assert_eq!(
                        refusal.deficit(),
                        fuel.saturating_sub(refusal.remaining_in_window()),
                    );
                    prop_assert_eq!(budget.total_charged(), pre_total);
                    prop_assert_eq!(budget.refusal_count(), expected_refusals);
                    if !rolled && pre_total > 0 {
                        // No roll on this arrival: the refusal charged
                        // nothing, so the window total is untouched.
                        prop_assert_eq!(budget.charged_in_window(), pre_window_charged);
                    }
                    if rolled {
                        // The roll reset the window before the refusal;
                        // the refusal itself charged nothing into it.
                        prop_assert_eq!(budget.charged_in_window(), 0);
                    }
                }
            }
        }
    }

    #[test]
    fn prop_cross_module_lease_ceiling_quota_composition(
        g in 1_u8..=200_u8,
        requested_ttl_ms in 60_000_u64..=20_000_000_u64,
        ceiling_seq in 10_u64..=500_u64,
        snap_seq in 0_u64..=500_u64,
        fuel_limit in 100_u64..=5_000_u64,
        call_fuel in 1_u64..=6_000_u64,
    ) {
        let table = LeasePolicyTable::default_policy();
        let Ok(terms) = table.negotiate_for_scope(
            OwnershipScope::DelegatedCapability,
            Some(requested_ttl_ms),
            true,
        ) else {
            return Err(TestCaseError::fail("delegated capability negotiation must succeed"));
        };
        let cap_ttl_secs = (terms.granted_ttl_ms / 1_000).max(1);

        let Some(query) = query_for_graph(g) else {
            return Err(TestCaseError::fail("valid variable name"));
        };
        let cap = CeilingQueryCap::issue(
            graph_id(g),
            &query,
            frontier_for("feed", ceiling_seq),
            cap_ttl_secs,
        );
        let snap = snapshot_for_graph(g);
        let quotas = AccountQuotas {
            max_worlds: 4,
            max_storage_bytes: 1_024 * 1_024,
            max_fuel_per_second: fuel_limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let mut budget = quotas.fuel_budget();
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_millis(200);
        let charge_res = budget.try_charge(t1, call_fuel);

        // Stepping the clock backward before t1 must never open a free window.
        prop_assert_eq!(budget.time_until_rollover(t0), FUEL_RATE_WINDOW);
        prop_assert_eq!(budget.remaining_at(t0), budget.remaining_in_window());

        if charge_res.is_ok() {
            prop_assert_eq!(budget.total_charged(), call_fuel);
            let serve_res = serve_within_ceiling(
                &cap,
                &query,
                &snap,
                &frontier_for("feed", snap_seq),
                &Profile::INITIAL,
                cap_ttl_secs - 1,
            );
            prop_assert_eq!(serve_res.is_ok(), snap_seq <= ceiling_seq);
            let expired_res = serve_within_ceiling(
                &cap,
                &query,
                &snap,
                &frontier_for("feed", snap_seq),
                &Profile::INITIAL,
                cap_ttl_secs,
            );
            prop_assert_eq!(expired_res.err(), Some(CeilingServeError::Expired));
        } else {
            prop_assert_eq!(budget.total_charged(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        }
    }
}
