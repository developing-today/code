#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants for `query_cap`, `query_ceiling`,
//! and `query_policy`.
//!
//! Covers:
//! - Strict expiry attenuation and expiration boundary agreement across
//!   `QueryCap` and `CeilingQueryCap`.
//! - `ClassifiedQueryContext` deny-wins clearance enforcement and remote-S3
//!   withholding via `serve_classified`.
//! - Default `S2` confidential classification for unlabeled graphs.
//! - `CeilingQueryCap` frontier monotonicity (`admits` and `serve_within_ceiling`).
//! - `QueryPathCap::from_cap` query membership and `serve_path` parity with `serve`.

use std::collections::HashMap;

use id_caps::query_cap::{QueryCap, QueryPathCap, serve, serve_classified, serve_path};
use id_caps::query_ceiling::{CeilingQueryCap, CeilingServeError, serve_within_ceiling};
use id_caps::query_policy::{ClassifiedQueryContext, QueryOrigin, QuerySensitivity};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

const ALL_SENS: [QuerySensitivity; 4] = [
    QuerySensitivity::S0,
    QuerySensitivity::S1,
    QuerySensitivity::S2,
    QuerySensitivity::S3,
];

fn arb_sens() -> impl Strategy<Value = QuerySensitivity> {
    (0usize..ALL_SENS.len()).prop_map(|i| ALL_SENS[i])
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn frontier_at(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

fn query_for(graph_id: u8) -> Query {
    let var = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

fn snapshot_for(graph_id: u8) -> Snapshot {
    let record =
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [graph_id; 32]));
    let triple = Triple::new(
        Term::typed(1, vec![10]),
        Term::typed(2, vec![20]),
        Term::typed(3, vec![30]),
    );
    Snapshot::new(vec![StoredAssertion {
        record,
        index: 0,
        graph: graph(graph_id),
        triple,
        source_record: None,
    }])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_query_cap_and_ceiling_cap_attenuation_and_expiry_agree(
        gid in 1u8..=200,
        expires_at in 100u64..10_000_000,
        delta in 0u64..100,
        now in 0u64..20_000_000,
    ) {
        let snap = snapshot_for(gid);
        let q = query_for(gid);
        let qcap = QueryCap::issue_for_snapshot(graph(gid), &q, &snap, expires_at);
        let ccap = CeilingQueryCap::issue(graph(gid), &q, frontier_at(10), expires_at);

        prop_assert_eq!(qcap.is_expired(now), now >= expires_at);
        prop_assert_eq!(ccap.is_expired(now), now >= expires_at);

        let narrower = expires_at.saturating_sub(delta);
        prop_assert!(qcap.attenuate(narrower).is_ok());
        prop_assert!(ccap.attenuate(narrower, frontier_at(10)).is_ok());

        let wider = expires_at.saturating_add(delta.max(1));
        prop_assert!(qcap.attenuate(wider).is_err());
        prop_assert!(ccap.attenuate(wider, frontier_at(10)).is_err());
    }

    #[test]
    fn prop_classified_query_context_enforces_clearance_and_remote_s3_withhold(
        gid in 1u8..=200,
        data_sens in arb_sens(),
        clearance in arb_sens(),
        origin in arb_origin(),
    ) {
        let snap = snapshot_for(gid);
        let q = query_for(gid);
        let cap = QueryCap::issue_for_snapshot(graph(gid), &q, &snap, 1_000);
        let mut classifications = HashMap::new();
        classifications.insert(graph(gid), data_sens);
        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);

        let res = serve_classified(&cap, &q, &snap, &Profile::INITIAL, 500, &ctx);
        let should_allow =
            clearance >= data_sens && !(origin == QueryOrigin::Remote && data_sens == QuerySensitivity::S3);
        // Main's classified serve withholds by returning an empty page,
        // never an error and never the rows (see query_cap_proptest's
        // classified_serve_never_widens_cap_authority on main).
        if should_allow {
            let page = res.unwrap();
            prop_assert_eq!(page.rows.len(), 1);
        } else {
            prop_assert_eq!(res.unwrap().rows.len(), 0);
        }
    }

    #[test]
    fn prop_unclassified_graph_defaults_to_s2_confidential(
        gid in 1u8..=200,
        clearance in arb_sens(),
        origin in arb_origin(),
    ) {
        let snap = snapshot_for(gid);
        let q = query_for(gid);
        let cap = QueryCap::issue_for_snapshot(graph(gid), &q, &snap, 1_000);
        let empty = HashMap::new();
        let ctx = ClassifiedQueryContext::new(&empty, clearance, origin);

        let res = serve_classified(&cap, &q, &snap, &Profile::INITIAL, 500, &ctx);
        if clearance >= QuerySensitivity::S2 {
            prop_assert_eq!(res.unwrap().rows.len(), 1);
        } else {
            prop_assert_eq!(res.unwrap().rows.len(), 0);
        }
    }

    #[test]
    fn prop_ceiling_query_cap_monotone_in_frontier_head_seq(
        gid in 1u8..=200,
        ceiling_seq in 0u64..1_000,
        presented_seq in 0u64..1_000,
    ) {
        let snap = snapshot_for(gid);
        let q = query_for(gid);
        let cap = CeilingQueryCap::issue(graph(gid), &q, frontier_at(ceiling_seq), 1_000);
        let presented = frontier_at(presented_seq);

        prop_assert_eq!(cap.admits(&presented), presented_seq <= ceiling_seq);
        let res = serve_within_ceiling(&cap, &q, &snap, &presented, &Profile::INITIAL, 500);
        if presented_seq <= ceiling_seq {
            prop_assert_eq!(res.unwrap().rows.len(), 1);
        } else {
            prop_assert_eq!(res, Err(CeilingServeError::AboveCeiling));
        }
    }

    #[test]
    fn prop_query_path_cap_from_cap_preserves_membership_and_serve_parity(
        gid in 1u8..=199,
        expires_at in 100u64..10_000,
        now in 0u64..20_000,
    ) {
        let snap = snapshot_for(gid);
        let q = query_for(gid);
        let other_q = query_for(gid + 1);
        let cap = QueryCap::issue_for_snapshot(graph(gid), &q, &snap, expires_at);
        let path_cap = QueryPathCap::from_cap(&cap);

        prop_assert!(path_cap.names(&q));
        prop_assert!(!path_cap.names(&other_q));
        prop_assert_eq!(path_cap.is_expired(now), cap.is_expired(now));

        if now < expires_at {
            let p1 = serve(&cap, &q, &snap, &Profile::INITIAL, now).unwrap();
            let p2 = serve_path(&path_cap, &q, &snap, &Profile::INITIAL, now).unwrap();
            prop_assert_eq!(p1.rows.len(), p2.rows.len());
        }
    }
}
