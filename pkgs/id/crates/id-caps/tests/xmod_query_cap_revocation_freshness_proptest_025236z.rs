//! Property-based tests for `query_cap` and `revocation_freshness` invariants.
//!
//! Covers:
//! - `QueryCap::issue` / `is_expired` / `attenuate` expiry monotonicity and `LaterExpiry` refusal.
//! - `QueryPathCap::from_cap` preservation and `PathIssueError::EmptyPathSet` on empty queries.
//! - `FreshnessContract` (`serve_and_name`, `max_age`, `at_least`, `stricter_of`) lattice laws.
//! - `revocation_freshness::decide` temporal staleness, unconfirmed refusal, and frontier ordering.

use id_caps::query_cap::{AttenuateError, PathIssueError, QueryCap, QueryPathCap};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessRefusal, NamespaceContracts, PolicyPosition, decide,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::signed_envelope::LogicalGraphId;
use id_core::graph::cursor::Frontier as HashFrontier;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use proptest::prelude::*;

fn make_query(graph_byte: u8) -> Result<Query, TestCaseError> {
    let var = Variable::new("s")
        .map_err(|e| TestCaseError::fail(format!("variable construction failed: {e:?}")))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn fresh_at(seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("revocations"), InputFrontier::list(seq, 0))])
}

proptest! {
    #[test]
    fn query_cap_expiry_attenuation_and_path_cap_conversion(
        graph_byte in any::<u8>(),
        pin_byte in any::<u8>(),
        base_exp in 100_u64..=100_000_u64,
        earlier_delta in 0_u64..=100_u64,
        later_delta in 1_u64..=1_000_u64,
        now in any::<u64>(),
    ) {
        let query = make_query(graph_byte)?;
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let pin = HashFrontier([pin_byte; 32]);
        let cap = QueryCap::issue(graph, &query, pin, base_exp);

        prop_assert_eq!(cap.is_expired(now), now >= base_exp);

        // Attenuating to an earlier or equal expiry succeeds.
        let att = match cap.attenuate(base_exp - earlier_delta) {
            Ok(c) => c,
            Err(e) => return Err(TestCaseError::fail(format!("valid attenuate failed: {e:?}"))),
        };
        prop_assert_eq!(att.graph, cap.graph);
        prop_assert_eq!(att.query_digest, cap.query_digest);
        prop_assert_eq!(att.frontier_pin, cap.frontier_pin);

        // Attenuating to a later expiry fails with LaterExpiry.
        let bad = cap.attenuate(base_exp + later_delta);
        prop_assert!(matches!(
            bad,
            Err(AttenuateError::LaterExpiry { cap_expires_at, requested })
                if cap_expires_at == base_exp && requested == base_exp + later_delta
        ), "expected Err(AttenuateError::LaterExpiry)");

        // Converting to QueryPathCap preserves query membership; empty path set is rejected.
        let path_cap = QueryPathCap::from_cap(&cap);
        prop_assert!(path_cap.names(&query));
        prop_assert_eq!(path_cap.is_expired(now), cap.is_expired(now));

        let empty_res = QueryPathCap::issue(graph, &[], pin, base_exp);
        prop_assert!(matches!(empty_res, Err(PathIssueError::EmptyPathSet)), "expected Err(PathIssueError::EmptyPathSet)");
    }

    #[test]
    fn freshness_contract_stricter_of_is_commutative_and_takes_tighter_bounds(
        age_a in 1_u64..=10_000_u64,
        age_b in 1_u64..=10_000_u64,
        seq_a in 0_u64..=10_000_u64,
        seq_b in 0_u64..=10_000_u64,
    ) {
        let ca = FreshnessContract::max_age(age_a).with_required(fresh_at(seq_a));
        let cb = FreshnessContract::max_age(age_b).with_required(fresh_at(seq_b));
        prop_assert!(ca.is_fail_closed());
        prop_assert!(!FreshnessContract::serve_and_name().is_fail_closed());

        let ab = match ca.stricter_of(&cb) {
            Ok(c) => c,
            Err(e) => return Err(TestCaseError::fail(format!("stricter_of failed: {e:?}"))),
        };
        let ba = match cb.stricter_of(&ca) {
            Ok(c) => c,
            Err(e) => return Err(TestCaseError::fail(format!("stricter_of failed: {e:?}"))),
        };
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(ab.max_age_secs(), Some(age_a.min(age_b)));
        prop_assert_eq!(ab.required(), Some(&fresh_at(seq_a.max(seq_b))));
    }

    #[test]
    fn revocation_freshness_decide_enforces_temporal_and_frontier_contracts(
        ns in "[a-z][a-z0-9_-]{1,12}",
        max_age in 1_u64..=1_000_u64,
        confirmed_at in 1_000_u64..=50_000_u64,
        elapsed in 0_u64..=2_000_u64,
        pos_seq in 0_u64..=100_u64,
        req_seq in 0_u64..=100_u64,
    ) {
        let now = confirmed_at + elapsed;
        let pos_unconf = PolicyPosition::unconfirmed(fresh_at(pos_seq));
        let pos_conf = PolicyPosition::confirmed(fresh_at(pos_seq), confirmed_at);

        // serve_and_name always serves.
        let open = FreshnessContract::serve_and_name();
        prop_assert!(decide(&ns, &open, &pos_unconf, now).is_served());

        // max_age refuses unconfirmed with NeverConfirmed.
        let age_contract = FreshnessContract::max_age(max_age);
        let d_unconf = decide(&ns, &age_contract, &pos_unconf, now);
        prop_assert!(matches!(d_unconf.refusal(), Some(FreshnessRefusal::NeverConfirmed)), "expected Some");

        // max_age serves confirmed iff elapsed <= max_age.
        let d_conf = decide(&ns, &age_contract, &pos_conf, now);
        if elapsed <= max_age {
            prop_assert!(d_conf.is_served());
        } else {
            prop_assert!(matches!(
                d_conf.refusal(),
                Some(FreshnessRefusal::Stale { age_secs, max_age_secs })
                    if *age_secs == elapsed && *max_age_secs == max_age
            ), "expected Some");
        }

        // NamespaceContracts routes declared namespace to its contract.
        let mut table = NamespaceContracts::new();
        table.declare(ns.clone(), FreshnessContract::at_least(fresh_at(req_seq)));
        let d_ns = table.decide(&ns, &pos_conf, now);
        prop_assert_eq!(d_ns.is_served(), pos_seq >= req_seq);
    }
}
