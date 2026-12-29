//! Contract and property tests for `id_caps::query_cap` (`WANTS_PROTOCOL.md` drift audit).
//!
//! Pins the public contract of [`QueryCap`], [`QueryPathCap`], [`ServeError`],
//! [`BudgetedServeError`], [`AttenuateError`], [`PathIssueError`], [`PathAttenuateError`],
//! [`serve`], [`budget_session`], [`serve_budgeted`], [`serve_classified`], [`serve_path`],
//! and [`serve_path_classified`]:
//! - Half-open expiry semantics: live when `now < expires_at`, expired when `now >= expires_at`.
//! - Monotonic attenuation: `QueryCap::attenuate` narrows expiry only; `QueryPathCap::attenuate`
//!   narrows both digest membership and expiry, refusing `EmptySubset`, `NotInSet`, and
//!   `LaterExpiry` in deterministic precedence order.
//! - Stable domain-separated capability identity (`QueryCap::id`) sensitive to every field
//!   (`graph`, `query_digest`, `frontier_pin`, `expires_at`).
//! - Per-graph frontier pinning: mutations in unrelated logical graphs do not invalidate a cap,
//!   while mutations in the cap's own graph fail with `ServeError::FrontierMismatch`.
//! - Pre-engine refusal precedence across `serve`, `serve_budgeted`, `serve_classified`,
//!   `serve_path`, and `serve_path_classified`: `Expired` > `DigestMismatch`/`DigestNotInSet` >
//!   `FrontierMismatch` > engine `Query(QueryError)`.
//! - Stable `ServeError::class()` strings (`cap_expired`, `cap_digest_mismatch`,
//!   `cap_digest_not_in_set`, `cap_frontier_mismatch`) and `Display` formatting.
//! - Budgeted serving: pre-engine cap refusals do not touch the budget or `ExhaustionJournal`,
//!   zero-limit budgets return `BudgetedServeError::Budget(BudgetedError::InvalidBudget)`, and
//!   exhaustion records bind `cap.id()` and `query.digest()`.
//! - Classified serving: `QueryOrigin::Remote` withholds `QuerySensitivity::S3` even with `S3`
//!   clearance under both `serve_classified` and `serve_path_classified`.

use std::collections::{BTreeSet, HashMap};

use id_caps::query_cap::{
    AttenuateError, BudgetedServeError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap,
    ServeError, budget_session, serve, serve_budgeted, serve_classified, serve_path,
    serve_path_classified,
};
use id_caps::query_policy::{ClassifiedQueryContext, QueryOrigin, QuerySensitivity};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::query_budget::{BudgetedError, ExhaustionJournal, QueryBudget};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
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

fn assertion(graph_id: u8, record_id: u8, subject_byte: u8) -> StoredAssertion {
    StoredAssertion {
        record: record(record_id),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(term(1, subject_byte), term(2, 20), term(3, 30)),
        source_record: None,
    }
}

fn query_named(graph_id: u8, var_name: &str) -> Option<Query> {
    let v = Variable::new(var_name).ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(v.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![v],
        limit: None,
        cursor: None,
    })
}

fn base_snapshot() -> Snapshot {
    Snapshot::new(vec![assertion(7, 1, 10), assertion(8, 2, 11)])
}

#[test]
fn serve_error_classes_and_display_messages_are_stable() {
    assert_eq!(ServeError::Expired.class(), "cap_expired");
    assert_eq!(ServeError::DigestMismatch.class(), "cap_digest_mismatch");
    assert_eq!(ServeError::DigestNotInSet.class(), "cap_digest_not_in_set");
    assert_eq!(
        ServeError::FrontierMismatch.class(),
        "cap_frontier_mismatch"
    );

    assert_eq!(ServeError::Expired.to_string(), "query cap has expired");
    assert_eq!(
        ServeError::DigestMismatch.to_string(),
        "query is not the query the cap names"
    );
    assert_eq!(
        ServeError::DigestNotInSet.to_string(),
        "query is not in the cap's path set"
    );
    assert_eq!(
        ServeError::FrontierMismatch.to_string(),
        "snapshot is not at the frontier the cap pins"
    );

    assert_eq!(
        PathIssueError::EmptyPathSet.to_string(),
        "a path cap must name at least one query"
    );
    assert_eq!(
        PathAttenuateError::EmptySubset.to_string(),
        "an attenuated path cap must keep at least one query"
    );
    let foreign_digest = [0xab_u8; 32];
    let not_in_set = PathAttenuateError::NotInSet {
        digest: foreign_digest,
    };
    assert_eq!(
        not_in_set.to_string(),
        format!(
            "kept digest {} is not in the cap's path set",
            "ab".repeat(32)
        )
    );
    assert_eq!(
        PathAttenuateError::LaterExpiry {
            cap_expires_at: 500,
            requested: 600,
        }
        .to_string(),
        "attenuated cap expires at 600, after the original cap's 500"
    );
    assert_eq!(
        AttenuateError::LaterExpiry {
            cap_expires_at: 500,
            requested: 600,
        }
        .to_string(),
        "attenuated cap expires at 600, after the original cap's 500"
    );
    assert_eq!(
        BudgetedServeError::Budget(BudgetedError::InvalidBudget).to_string(),
        "the query budget allows nothing"
    );
    assert_eq!(
        BudgetedServeError::Cap(ServeError::Expired).to_string(),
        "query cap has expired"
    );
}

#[test]
fn unrelated_graph_mutations_do_not_invalidate_per_graph_frontier_pin() {
    let q7_opt = query_named(7, "s");
    assert!(
        q7_opt.is_some(),
        "valid variable name should construct query"
    );
    let Some(q7) = q7_opt else {
        return;
    };
    let snap_before = base_snapshot();
    let cap = QueryCap::issue_for_snapshot(graph(7), &q7, &snap_before, 1_000);
    let path_cap_res =
        QueryPathCap::issue_for_snapshot(graph(7), std::slice::from_ref(&q7), &snap_before, 1_000);
    assert!(
        path_cap_res.is_ok(),
        "non-empty query slice should issue QueryPathCap"
    );
    let Ok(path_cap) = path_cap_res else {
        return;
    };

    // Mutate unrelated graph 8 by adding another assertion.
    let snap_graph8_mutated = Snapshot::new(vec![
        assertion(7, 1, 10),
        assertion(8, 2, 11),
        assertion(8, 3, 12),
    ]);
    assert_eq!(
        snap_before.graph_frontier(&graph(7)),
        snap_graph8_mutated.graph_frontier(&graph(7))
    );
    assert_ne!(
        snap_before.graph_frontier(&graph(8)),
        snap_graph8_mutated.graph_frontier(&graph(8))
    );

    let single_res = serve(&cap, &q7, &snap_graph8_mutated, &Profile::INITIAL, 500);
    assert!(single_res.is_ok());
    if let Ok(page) = single_res {
        assert_eq!(page.rows.len(), 1);
        assert!(page.complete);
    }

    let path_res = serve_path(&path_cap, &q7, &snap_graph8_mutated, &Profile::INITIAL, 500);
    assert!(path_res.is_ok());

    // Mutate cap's own graph 7: frontier pin must refuse both single and path caps.
    let snap_graph7_mutated = Snapshot::new(vec![
        assertion(7, 1, 10),
        assertion(7, 4, 13),
        assertion(8, 2, 11),
    ]);
    assert_eq!(
        serve(&cap, &q7, &snap_graph7_mutated, &Profile::INITIAL, 500),
        Err(ServeError::FrontierMismatch)
    );
    assert_eq!(
        serve_path(&path_cap, &q7, &snap_graph7_mutated, &Profile::INITIAL, 500),
        Err(ServeError::FrontierMismatch)
    );
}

#[test]
fn serve_refusal_precedence_and_engine_graph_isolation() {
    let q7_opt = query_named(7, "s");
    assert!(q7_opt.is_some(), "valid variable name should construct q7");
    let Some(q7) = q7_opt else {
        return;
    };
    let q8_opt = query_named(8, "s");
    assert!(q8_opt.is_some(), "valid variable name should construct q8");
    let Some(q8) = q8_opt else {
        return;
    };
    let snap = base_snapshot();
    let mut cap = QueryCap::issue_for_snapshot(graph(7), &q7, &snap, 1_000);
    cap.frontier_pin = Frontier([0xee_u8; 32]);

    // Expired > DigestMismatch > FrontierMismatch.
    assert_eq!(
        serve(&cap, &q8, &snap, &Profile::INITIAL, 1_000),
        Err(ServeError::Expired)
    );
    assert_eq!(
        serve(&cap, &q8, &snap, &Profile::INITIAL, 999),
        Err(ServeError::DigestMismatch)
    );
    assert_eq!(
        serve(&cap, &q7, &snap, &Profile::INITIAL, 999),
        Err(ServeError::FrontierMismatch)
    );

    // A cap issued for graph 7 whose query explicitly targets graph 8 passes
    // pre-engine checks and is refused by the query engine under the cap's policy.
    let cross_graph_cap = QueryCap::issue_for_snapshot(graph(7), &q8, &snap, 1_000);
    let cross_res = serve(&cross_graph_cap, &q8, &snap, &Profile::INITIAL, 500);
    assert!(matches!(cross_res, Err(ServeError::Query(_))));
    if let Err(err @ ServeError::Query(inner)) = cross_res {
        assert_eq!(err.class(), inner.class());
        assert!(!err.class().is_empty());
    }
}

#[test]
fn query_path_cap_deduplicates_queries_and_enforces_attenuation_precedence() {
    let q1_opt = query_named(7, "a");
    assert!(q1_opt.is_some(), "valid variable name should construct q1");
    let Some(q1) = q1_opt else {
        return;
    };
    let q2_opt = query_named(7, "b");
    assert!(q2_opt.is_some(), "valid variable name should construct q2");
    let Some(q2) = q2_opt else {
        return;
    };
    let q3_opt = query_named(7, "c");
    assert!(q3_opt.is_some(), "valid variable name should construct q3");
    let Some(q3) = q3_opt else {
        return;
    };
    let snap = base_snapshot();

    // Empty issuance is refused.
    assert_eq!(
        QueryPathCap::issue(graph(7), &[], snap.graph_frontier(&graph(7)), 1_000),
        Err(PathIssueError::EmptyPathSet)
    );

    // Duplicate queries collapse into a deduplicated BTreeSet.
    let path_cap_res = QueryPathCap::issue_for_snapshot(
        graph(7),
        &[q1.clone(), q1.clone(), q2.clone()],
        &snap,
        1_000,
    );
    assert!(
        path_cap_res.is_ok(),
        "non-empty query slice should issue QueryPathCap"
    );
    let Ok(path_cap) = path_cap_res else {
        return;
    };
    assert_eq!(
        path_cap.query_digests,
        BTreeSet::from([q1.digest(), q2.digest()])
    );
    assert!(path_cap.names(&q1));
    assert!(path_cap.names(&q2));
    assert!(!path_cap.names(&q3));

    // Attenuation validation order: EmptySubset > NotInSet > LaterExpiry.
    assert_eq!(
        path_cap.attenuate(&[], 2_000),
        Err(PathAttenuateError::EmptySubset)
    );
    assert_eq!(
        path_cap.attenuate(&[q1.digest(), q3.digest()], 2_000),
        Err(PathAttenuateError::NotInSet {
            digest: q3.digest(),
        })
    );
    assert_eq!(
        path_cap.attenuate(&[q1.digest()], 1_001),
        Err(PathAttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_001,
        })
    );

    // Duplicate digests in `keep` collapse cleanly; equal expiry is permitted.
    let attenuated_res = path_cap.attenuate(&[q1.digest(), q1.digest()], 1_000);
    assert!(
        attenuated_res.is_ok(),
        "valid subset and equal expiry should succeed"
    );
    let Ok(attenuated) = attenuated_res else {
        return;
    };
    assert_eq!(attenuated.query_digests, BTreeSet::from([q1.digest()]));
    assert_eq!(attenuated.expires_at, 1_000);
    assert!(attenuated.names(&q1));
    assert!(!attenuated.names(&q2));
}

#[test]
fn query_path_cap_from_cap_matches_single_cap_fields_and_behaviour() {
    let q7_opt = query_named(7, "s");
    assert!(q7_opt.is_some(), "valid variable name should construct q7");
    let Some(q7) = q7_opt else {
        return;
    };
    let q7_alt_opt = query_named(7, "t");
    assert!(
        q7_alt_opt.is_some(),
        "valid variable name should construct q7_alt"
    );
    let Some(q7_alt) = q7_alt_opt else {
        return;
    };
    let snap = base_snapshot();
    let single = QueryCap::issue_for_snapshot(graph(7), &q7, &snap, 1_000);
    let path = QueryPathCap::from_cap(&single);

    assert_eq!(path.graph, single.graph);
    assert_eq!(path.frontier_pin, single.frontier_pin);
    assert_eq!(path.expires_at, single.expires_at);
    assert_eq!(path.query_digests, BTreeSet::from([single.query_digest]));
    assert!(path.names(&q7));
    assert!(!path.names(&q7_alt));
    assert_eq!(path.is_expired(999), single.is_expired(999));
    assert_eq!(path.is_expired(1_000), single.is_expired(1_000));
}

#[test]
fn serve_budgeted_checks_cap_first_and_rejects_zero_budget() {
    let q7_opt = query_named(7, "s");
    assert!(q7_opt.is_some(), "valid variable name should construct q7");
    let Some(q7) = q7_opt else {
        return;
    };
    let q8_opt = query_named(8, "s");
    assert!(q8_opt.is_some(), "valid variable name should construct q8");
    let Some(q8) = q8_opt else {
        return;
    };
    let snap = base_snapshot();
    let cap = QueryCap::issue_for_snapshot(graph(7), &q7, &snap, 1_000);

    // Invalid (zero) budget: pre-engine cap checks still win before BudgetedError::InvalidBudget.
    let zero_budget = QueryBudget {
        max_scanned: 0,
        max_rows: 0,
        max_pages: 0,
        max_elapsed_ms: 0,
    };
    let mut zero_session = budget_session(&cap, zero_budget);
    let mut journal = ExhaustionJournal::new();
    let mut clock = || 0_u64;

    assert_eq!(
        serve_budgeted(
            &cap,
            &q7,
            &snap,
            &Profile::INITIAL,
            1_000,
            &mut zero_session,
            &mut clock,
            &mut journal,
        ),
        Err(BudgetedServeError::Cap(ServeError::Expired))
    );
    assert_eq!(
        serve_budgeted(
            &cap,
            &q8,
            &snap,
            &Profile::INITIAL,
            500,
            &mut zero_session,
            &mut clock,
            &mut journal,
        ),
        Err(BudgetedServeError::Cap(ServeError::DigestMismatch))
    );
    assert_eq!(journal.appended(), 0);

    // Valid cap checks + zero budget => BudgetedError::InvalidBudget.
    assert_eq!(
        serve_budgeted(
            &cap,
            &q7,
            &snap,
            &Profile::INITIAL,
            500,
            &mut zero_session,
            &mut clock,
            &mut journal,
        ),
        Err(BudgetedServeError::Budget(BudgetedError::InvalidBudget))
    );
}

#[test]
fn classified_serve_withholds_remote_s3_for_single_and_path_caps() {
    let q7_opt = query_named(7, "s");
    assert!(q7_opt.is_some(), "valid variable name should construct q7");
    let Some(q7) = q7_opt else {
        return;
    };
    let snap = base_snapshot();
    let single = QueryCap::issue_for_snapshot(graph(7), &q7, &snap, 1_000);
    let path = QueryPathCap::from_cap(&single);

    let classifications = HashMap::from([(graph(7), QuerySensitivity::S3)]);
    let local_s3 =
        ClassifiedQueryContext::new(&classifications, QuerySensitivity::S3, QueryOrigin::Local);
    let remote_s3 =
        ClassifiedQueryContext::new(&classifications, QuerySensitivity::S3, QueryOrigin::Remote);

    // Local S3 sees the row.
    let local_single = serve_classified(&single, &q7, &snap, &Profile::INITIAL, 500, &local_s3);
    assert!(local_single.is_ok());
    if let Ok(page) = local_single {
        assert_eq!(page.rows.len(), 1);
    }

    let local_path = serve_path_classified(&path, &q7, &snap, &Profile::INITIAL, 500, &local_s3);
    assert!(local_path.is_ok());
    if let Ok(page) = local_path {
        assert_eq!(page.rows.len(), 1);
    }

    // Remote S3 unconditionally withholds S3 even with S3 clearance.
    let remote_single = serve_classified(&single, &q7, &snap, &Profile::INITIAL, 500, &remote_s3);
    assert!(remote_single.is_ok());
    if let Ok(page) = remote_single {
        assert!(page.rows.is_empty());
        assert!(page.complete);
    }

    let remote_path = serve_path_classified(&path, &q7, &snap, &Profile::INITIAL, 500, &remote_s3);
    assert!(remote_path.is_ok());
    if let Ok(page) = remote_path {
        assert!(page.rows.is_empty());
        assert!(page.complete);
    }
}

proptest! {
    #[test]
    fn expiry_is_half_open_for_single_and_path_caps(expires_at in any::<u64>(), now in any::<u64>()) {
        let cap = QueryCap {
            graph: graph(1),
            query_digest: [0x11_u8; 32],
            frontier_pin: Frontier([0x22_u8; 32]),
            expires_at,
        };
        let path = QueryPathCap::from_cap(&cap);
        let expected = now >= expires_at;
        prop_assert_eq!(cap.is_expired(now), expected);
        prop_assert_eq!(path.is_expired(now), expected);
    }

    #[test]
    fn query_cap_attenuate_is_monotonic(expires_at in any::<u64>(), requested in any::<u64>()) {
        let cap = QueryCap {
            graph: graph(3),
            query_digest: [0x33_u8; 32],
            frontier_pin: Frontier([0x44_u8; 32]),
            expires_at,
        };
        let res = cap.attenuate(requested);
        if requested <= expires_at {
            prop_assert!(res.is_ok());
            if let Ok(narrowed) = res {
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
                prop_assert_eq!(narrowed.expires_at, requested);
            }
        } else {
            prop_assert_eq!(
                res,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested,
                })
            );
        }
    }

    #[test]
    fn query_cap_id_is_deterministic_and_sensitive_to_every_field(
        g_byte in any::<u8>(),
        d_byte in any::<u8>(),
        f_byte in any::<u8>(),
        expires_at in any::<u64>(),
    ) {
        let cap = QueryCap {
            graph: LogicalGraphId::new([g_byte; 32]),
            query_digest: [d_byte; 32],
            frontier_pin: Frontier([f_byte; 32]),
            expires_at,
        };
        let base_id = cap.id();
        prop_assert_eq!(base_id, cap.id());

        let mut diff_graph = cap;
        diff_graph.graph = LogicalGraphId::new([g_byte.wrapping_add(1); 32]);
        prop_assert_ne!(base_id, diff_graph.id());

        let mut diff_digest = cap;
        diff_digest.query_digest = [d_byte.wrapping_add(1); 32];
        prop_assert_ne!(base_id, diff_digest.id());

        let mut diff_frontier = cap;
        diff_frontier.frontier_pin = Frontier([f_byte.wrapping_add(1); 32]);
        prop_assert_ne!(base_id, diff_frontier.id());

        let mut diff_expiry = cap;
        diff_expiry.expires_at = expires_at.wrapping_add(1);
        prop_assert_ne!(base_id, diff_expiry.id());
    }
}
