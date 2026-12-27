//! Cross-module property-based tests for `query_ceiling` and `query_cap`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T02:31:54Z
//! - Timestamp (America/Chicago): 2026-12-26T20:31:54-06:00
//! - Randomization seed: `Gemini|2026-12-27T02:31:54Z|2026-12-26T20:31:54-06:00`
//! - Refs: #4403, #25105

use id_caps::query_cap::{AttenuateError, QueryCap, QueryPathCap, ServeError, serve};
use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn make_graph(id: u8) -> LogicalGraphId {
    LogicalGraphId::new([id; 32])
}

fn make_record(id: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [id; 32]))
}

fn make_query(graph_id: u8) -> Option<Query> {
    let var = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(make_graph(graph_id)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn make_snapshot(graph_id: u8) -> Snapshot {
    let a = StoredAssertion {
        record: make_record(graph_id.wrapping_add(1)),
        index: 0,
        graph: make_graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![graph_id]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![a])
}

fn make_frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #[test]
    fn prop_ceiling_query_cap_attenuation_and_admits_monotonicity(
        graph_id in 1u8..=200,
        ceiling_seq in 0u64..=10_000,
        target_seq in 0u64..=10_000,
        expires_at in 10u64..=100_000,
        new_expiry in 0u64..=100_000,
        now in 0u64..=100_000,
    ) {
        let Some(query) = make_query(graph_id) else {
            prop_assert!(false, "valid variable name must construct query");
            return Ok(());
        };
        let cap = CeilingQueryCap::issue(
            make_graph(graph_id),
            &query,
            make_frontier(ceiling_seq),
            expires_at,
        );

        prop_assert!(cap.matches_query(&query));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        prop_assert_eq!(cap.admits(&make_frontier(target_seq)), target_seq <= ceiling_seq);

        let att = cap.attenuate(new_expiry, make_frontier(target_seq));
        if new_expiry > expires_at {
            prop_assert_eq!(
                att,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: new_expiry,
                })
            );
        } else if target_seq > ceiling_seq {
            prop_assert_eq!(att, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            prop_assert!(att.is_ok());
            if let Ok(narrower) = att {
                prop_assert_eq!(narrower.expires_at, new_expiry);
                prop_assert_eq!(narrower.query_digest, cap.query_digest);
                prop_assert!(narrower.admits(&make_frontier(target_seq)));
            }
        }
    }

    #[test]
    fn prop_query_cap_and_ceiling_serve_agree_on_expiry_and_isolation(
        graph_id in 1u8..=100,
        ceiling_seq in 5u64..=500,
        obs_seq in 0u64..=600,
        expires_at in 100u64..=10_000,
        now in 0u64..=10_100,
        att_expiry in 0u64..=10_100,
    ) {
        let Some(query) = make_query(graph_id) else {
            prop_assert!(false, "query construction failed");
            return Ok(());
        };
        let snapshot = make_snapshot(graph_id);
        let g = make_graph(graph_id);

        let qcap = QueryCap::issue_for_snapshot(g, &query, &snapshot, expires_at);
        let ccap = CeilingQueryCap::issue(g, &query, make_frontier(ceiling_seq), expires_at);

        // QueryCap attenuation rejects strictly later expiries.
        let q_att = qcap.attenuate(att_expiry);
        if att_expiry > expires_at {
            prop_assert_eq!(
                q_att,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: att_expiry,
                })
            );
        } else {
            prop_assert!(q_att.is_ok());
        }

        // QueryPathCap::from_cap preserves query membership and expiry.
        let path_cap = QueryPathCap::from_cap(&qcap);
        prop_assert!(path_cap.names(&query));
        prop_assert_eq!(path_cap.is_expired(now), qcap.is_expired(now));

        // Serve behavior agrees on expiry and enforces ceiling bound.
        let q_serve = serve(&qcap, &query, &snapshot, &Profile::INITIAL, now);
        let c_serve = serve_within_ceiling(
            &ccap,
            &query,
            &snapshot,
            &make_frontier(obs_seq),
            &Profile::INITIAL,
            now,
        );

        if now >= expires_at {
            prop_assert!(matches!(q_serve, Err(ServeError::Expired { .. })), "expected Expired");
            prop_assert!(matches!(c_serve, Err(CeilingServeError::Expired { .. })), "expected Expired");
        } else {
            prop_assert!(q_serve.is_ok());
            if obs_seq <= ceiling_seq {
                prop_assert!(c_serve.is_ok());
            } else {
                prop_assert!(matches!(
                    c_serve,
                    Err(CeilingServeError::AboveCeiling)
                ));
            }
        }
    }
}
