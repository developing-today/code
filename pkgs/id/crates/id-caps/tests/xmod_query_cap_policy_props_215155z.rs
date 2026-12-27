//! Cross-module property tests for `query_cap`, `query_ceiling`, and
//! `query_policy` capability confinement, freshness ceilings, monotonic
//! attenuation, and sensitivity/origin classification invariants.
//!
//! Producer Run 64 (`2026-12-24T21:51:55Z` / `2026-12-24T15:51:55-06:00`),
//! Rank #1 slice (`query_cap × query_ceiling × query_policy`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_caps::query_cap::{
    AttenuateError, QueryCap, QueryPathCap, ServeError, serve, serve_classified, serve_path,
};
use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_caps::query_policy::{ClassifiedQueryContext, QueryOrigin, QuerySensitivity};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use id_core::signed_envelope::LogicalGraphId;
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use proptest::prelude::*;

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn term(tag: u8, byte: u8) -> Term {
    Term::typed(u64::from(tag), vec![byte])
}

fn assertion(graph_id: u8, record_id: u8) -> StoredAssertion {
    StoredAssertion {
        record: record(record_id),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(term(1, 10), term(2, 20), term(3, 30)),
        source_record: None,
    }
}

fn var(name: &str) -> Variable {
    Variable::new(name).unwrap()
}

fn query_for(graph_id: u8) -> Query {
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(var("s"))),
            predicate: None,
            object: None,
        }],
        projection: vec![var("s")],
        limit: None,
        cursor: None,
    }
}

fn frontier_at(head_seq: u64) -> Frontier {
    Frontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

fn sensitivity_from_idx(idx: u8) -> QuerySensitivity {
    match idx % 3 {
        0 => QuerySensitivity::S0,
        1 => QuerySensitivity::S2,
        _ => QuerySensitivity::S3,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `QueryCap` + `ClassifiedQueryContext` enforce S3 remote withholding,
    /// clearance bounds, and monotonic expiry attenuation.
    #[test]
    fn query_cap_and_classified_policy_enforce_s3_origin_clearance_and_attenuation(
        gid in 1u8..=200,
        expires_at in 100u64..=100_000,
        shrink in 0u64..=50,
        widen in 1u64..=50,
        graph_sens_idx in 0u8..=2,
        clearance_idx in 0u8..=2,
        is_remote in any::<bool>(),
    ) {
        let other_gid = if gid == 255 { 1 } else { gid + 1 };
        let snapshot = Snapshot::new(vec![assertion(gid, 1), assertion(other_gid, 2)]);
        let query = query_for(gid);
        let cap = QueryCap::issue_for_snapshot(graph(gid), &query, &snapshot, expires_at);

        // Monotonic attenuation succeeds for <= expires_at and rejects > expires_at.
        let narrowed_exp = expires_at.saturating_sub(shrink);
        let narrowed = cap.attenuate(narrowed_exp).unwrap();
        prop_assert!(!narrowed.is_expired(narrowed_exp.saturating_sub(1)));
        prop_assert!(matches!(
            cap.attenuate(expires_at.saturating_add(widen)),
            Err(AttenuateError::LaterExpiry { .. })
        ), "expected Err(AttenuateError::LaterExpiry)");

        let graph_sens = sensitivity_from_idx(graph_sens_idx);
        let clearance = sensitivity_from_idx(clearance_idx);
        let origin = if is_remote {
            QueryOrigin::Remote
        } else {
            QueryOrigin::Local
        };

        let mut catalogue = HashMap::new();
        catalogue.insert(graph(gid), graph_sens);
        let ctx = ClassifiedQueryContext::new(&catalogue, clearance, origin);
        prop_assert_eq!(ctx.effective_sensitivity(&graph(gid)), graph_sens);

        let now = narrowed_exp.saturating_sub(1);
        let res = serve_classified(&narrowed, &query, &snapshot, &Profile::INITIAL, now, &ctx);

        if ctx.permits_classification(&graph(gid)) {
            let page = res.unwrap();
            prop_assert_eq!(page.rows.len(), 1);
        } else {
            // The classified policy is a deny-wins row filter, not a
            // serve refusal: an unpermitted classification serves an
            // empty page.
            let page = res.unwrap();
            prop_assert_eq!(page.rows.len(), 0);
        }
    }

    /// `serve` rejects expired caps, mismatched query digests, and mismatched
    /// snapshot frontiers deterministically.
    #[test]
    fn query_cap_expiry_digest_and_frontier_mismatch_fail_closed(
        gid in 1u8..=120,
        expires_at in 50u64..=50_000,
        past_delta in 0u64..=500,
    ) {
        let other_gid = gid + 1;
        let snapshot = Snapshot::new(vec![assertion(gid, 1), assertion(other_gid, 2)]);
        let query = query_for(gid);
        let other_query = query_for(other_gid);
        let cap = QueryCap::issue_for_snapshot(graph(gid), &query, &snapshot, expires_at);

        // Expired at or after expires_at.
        let now_exp = expires_at.saturating_add(past_delta);
        prop_assert!(matches!(
            serve(&cap, &query, &snapshot, &Profile::INITIAL, now_exp),
            Err(ServeError::Expired)
        ), "expected Err(ServeError::Expired)");

        // Wrong query digest fails closed.
        let now_ok = expires_at - 1;
        prop_assert!(matches!(
            serve(&cap, &other_query, &snapshot, &Profile::INITIAL, now_ok),
            Err(ServeError::DigestMismatch)
        ), "expected Err(ServeError::DigestMismatch)");

        // Snapshot with a mutated frontier on the cap's graph fails closed.
        let mutated_snap = Snapshot::new(vec![assertion(gid, 99), assertion(other_gid, 2)]);
        prop_assert!(matches!(
            serve(&cap, &query, &mutated_snap, &Profile::INITIAL, now_ok),
            Err(ServeError::FrontierMismatch)
        ), "expected Err(ServeError::FrontierMismatch)");
    }

    /// `CeilingQueryCap` enforces monotonic expiry and freshness-frontier
    /// attenuation and rejects above-ceiling or expired serves.
    #[test]
    fn ceiling_query_cap_monotonic_attenuation_and_frontier_enforcement(
        gid in 1u8..=150,
        ceiling_seq in 10u64..=1_000,
        lower_delta in 0u64..=10,
        higher_delta in 1u64..=50,
        expires_at in 100u64..=10_000,
        shrink_exp in 0u64..=50,
        widen_exp in 1u64..=50,
    ) {
        let snapshot = Snapshot::new(vec![assertion(gid, 1)]);
        let query = query_for(gid);
        let cap = CeilingQueryCap::issue(graph(gid), &query, frontier_at(ceiling_seq), expires_at);
        prop_assert!(cap.matches_query(&query));

        let lower_seq = ceiling_seq.saturating_sub(lower_delta);
        let higher_seq = ceiling_seq.saturating_add(higher_delta);
        let lower_frontier = frontier_at(lower_seq);
        let higher_frontier = frontier_at(higher_seq);

        prop_assert!(cap.admits(&lower_frontier));
        prop_assert!(!cap.admits(&higher_frontier));

        // Attenuating expiry down and ceiling down succeeds.
        let att_exp = expires_at.saturating_sub(shrink_exp);
        let attenuated = cap.attenuate(att_exp, lower_frontier.clone()).unwrap();
        prop_assert_eq!(attenuated.remaining_ttl_secs(att_exp.saturating_sub(1)), 1);

        // Widening expiry fails closed with LaterExpiry.
        prop_assert!(matches!(
            cap.attenuate(expires_at.saturating_add(widen_exp), lower_frontier.clone()),
            Err(CeilingAttenuateError::LaterExpiry { .. })
        ), "expected Err(CeilingAttenuateError::LaterExpiry)");

        // Raising ceiling fails closed with RaisedCeiling.
        prop_assert_eq!(
            cap.attenuate(att_exp, higher_frontier.clone()),
            Err(CeilingAttenuateError::RaisedCeiling)
        );

        let now_ok = att_exp.saturating_sub(1);
        let page = serve_within_ceiling(
            &attenuated,
            &query,
            &snapshot,
            &lower_frontier,
            &Profile::INITIAL,
            now_ok,
        )
        .unwrap();
        prop_assert_eq!(page.rows.len(), 1);

        let above_err = serve_within_ceiling(
            &attenuated,
            &query,
            &snapshot,
            &higher_frontier,
            &Profile::INITIAL,
            now_ok,
        )
        .unwrap_err();
        prop_assert!(matches!(above_err, CeilingServeError::AboveCeiling), "expected CeilingServeError::AboveCeiling");
        prop_assert!(above_err.is_frontier_refusal());

        let exp_err = serve_within_ceiling(
            &attenuated,
            &query,
            &snapshot,
            &lower_frontier,
            &Profile::INITIAL,
            att_exp,
        )
        .unwrap_err();
        prop_assert!(matches!(exp_err, CeilingServeError::Expired), "expected CeilingServeError::Expired");
        prop_assert!(exp_err.is_cap_refusal());
    }

    /// `QueryPathCap::from_cap` preserves single-query confinement and fails
    /// closed on mismatched queries or expired serves.
    #[test]
    fn query_path_cap_from_cap_preserves_confinement_and_expiry(
        gid in 1u8..=150,
        expires_at in 100u64..=10_000,
    ) {
        let other_gid = gid + 1;
        let snapshot = Snapshot::new(vec![assertion(gid, 1), assertion(other_gid, 2)]);
        let query = query_for(gid);
        let other_query = query_for(other_gid);
        let cap = QueryCap::issue_for_snapshot(graph(gid), &query, &snapshot, expires_at);
        let path_cap = QueryPathCap::from_cap(&cap);

        prop_assert!(path_cap.names(&query));
        prop_assert!(!path_cap.names(&other_query));

        let now_ok = expires_at - 1;
        let page = serve_path(&path_cap, &query, &snapshot, &Profile::INITIAL, now_ok).unwrap();
        prop_assert_eq!(page.rows.len(), 1);

        prop_assert!(matches!(
            serve_path(&path_cap, &other_query, &snapshot, &Profile::INITIAL, now_ok),
            Err(ServeError::DigestNotInSet)
        ), "expected Err(ServeError::DigestNotInSet)");
        prop_assert!(matches!(
            serve_path(&path_cap, &query, &snapshot, &Profile::INITIAL, expires_at),
            Err(ServeError::Expired)
        ), "expected Err(ServeError::Expired)");
    }
}
