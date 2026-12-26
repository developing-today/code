//! Defensive offline-replay verification suite for `id_caps::query_cap_terms` (Refs #31992).
//!
//! Validates query capability read terms (IDEA-0500 slice 3): `ReadMode::covers`
//! lattice, `freshness_narrows` partial order, non-widening `attenuate`, strict
//! pre-engine check precedence in `serve_terms` (expiry -> mode -> namespace ->
//! freshness -> cap), and `PositionToken` revocation-freshness enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_core::graph::query::{Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable};
use id_core::graph::read_freshness::{FreshnessContract, PolicyView, PositionToken};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn make_snapshot() -> Snapshot {
    let assertion = |graph_id: u8, record_id: u8| StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [record_id; 32],
        )),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![assertion(7, 1), assertion(8, 2)])
}

fn make_query() -> Query {
    let s = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(7)),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    }
}

fn make_terms(freshness: FreshnessContract, mode: ReadMode) -> (QueryCapTerms, Snapshot, Query) {
    let snapshot = make_snapshot();
    let query = make_query();
    let cap = QueryCap::issue_for_snapshot(graph(7), &query, &snapshot, 1_000);
    (
        QueryCapTerms::new(cap, "notes", freshness, mode),
        snapshot,
        query,
    )
}

fn make_view(namespace: &str, revision: u64, seq: u64, confirmed_at_ms: Option<u64>) -> PolicyView {
    PolicyView {
        namespace: namespace.to_owned(),
        policy_revision: revision,
        journal_seq: seq,
        confirmed_at_ms,
    }
}

#[test]
fn read_mode_and_freshness_narrowing_lattices() {
    assert!(ReadMode::Live.covers(ReadMode::Live));
    assert!(ReadMode::Live.covers(ReadMode::OneShot));
    assert!(ReadMode::OneShot.covers(ReadMode::OneShot));
    assert!(!ReadMode::OneShot.covers(ReadMode::Live));

    let serve_and_name = FreshnessContract::ServeAndName;
    let fresh_5s = FreshnessContract::RequireFreshProof { max_age_ms: 5_000 };
    let fresh_1s = FreshnessContract::RequireFreshProof { max_age_ms: 1_000 };

    assert!(freshness_narrows(serve_and_name, serve_and_name));
    assert!(freshness_narrows(fresh_5s, serve_and_name));
    assert!(freshness_narrows(fresh_1s, fresh_5s));
    assert!(freshness_narrows(fresh_5s, fresh_5s));
    assert!(!freshness_narrows(serve_and_name, fresh_5s));
    assert!(!freshness_narrows(fresh_5s, fresh_1s));
}

#[test]
fn attenuate_narrows_all_axes_and_refuses_any_widening() {
    let (parent, _, _) = make_terms(
        FreshnessContract::RequireFreshProof { max_age_ms: 5_000 },
        ReadMode::Live,
    );

    let child = parent
        .attenuate(Narrowing {
            expires_at: Some(800),
            freshness: Some(FreshnessContract::RequireFreshProof { max_age_ms: 2_000 }),
            mode: Some(ReadMode::OneShot),
        })
        .unwrap();
    assert_eq!(child.namespace, "notes");
    assert_eq!(child.mode, ReadMode::OneShot);
    assert_eq!(
        child.freshness,
        FreshnessContract::RequireFreshProof { max_age_ms: 2_000 }
    );

    // Widening expiry fails.
    assert!(matches!(
        child.attenuate(Narrowing {
            expires_at: Some(900),
            ..Narrowing::default()
        }),
        Err(TermsAttenuateError::Expiry(_))
    ));

    // Loosening freshness fails.
    assert!(matches!(
        child.attenuate(Narrowing {
            freshness: Some(FreshnessContract::ServeAndName),
            ..Narrowing::default()
        }),
        Err(TermsAttenuateError::LooserFreshness { .. })
    ));

    // Upgrading OneShot -> Live fails.
    assert_eq!(
        child.attenuate(Narrowing {
            mode: Some(ReadMode::Live),
            ..Narrowing::default()
        }),
        Err(TermsAttenuateError::WiderMode)
    );
}

#[test]
fn serve_terms_enforces_expiry_before_mode_and_namespace() {
    let (terms, snapshot, query) = make_terms(FreshnessContract::ServeAndName, ReadMode::OneShot);
    let wrong_view = make_view("other-ns", 1, 1, Some(10_000));
    let ctx = ReadContext {
        view: &wrong_view,
        presented: None,
        requested: ReadMode::Live,
        now_secs: 1_000, // expired (cap expires at 1_000)
        now_ms: 10_000,
    };

    assert_eq!(
        serve_terms(&terms, &query, &snapshot, &Profile::default()Profile::INITIAL, ctx).unwrap_err(),
        TermsServeError::Cap(ServeError::Expired)
    );
}

#[test]
fn serve_terms_refuses_live_mode_under_oneshot_grant_and_namespace_mismatch() {
    let (terms, snapshot, query) = make_terms(FreshnessContract::ServeAndName, ReadMode::OneShot);
    let wrong_view = make_view("foreign", 1, 1, Some(5_000));

    let live_ctx = ReadContext {
        view: &wrong_view,
        presented: None,
        requested: ReadMode::Live,
        now_secs: 500,
        now_ms: 5_000,
    };
    assert_eq!(
        serve_terms(&terms, &query, &snapshot, &Profile::default()Profile::INITIAL, live_ctx).unwrap_err(),
        TermsServeError::LiveNotGranted
    );

    let ns_ctx = ReadContext {
        view: &wrong_view,
        presented: None,
        requested: ReadMode::OneShot,
        now_secs: 500,
        now_ms: 5_000,
    };
    assert_eq!(
        serve_terms(&terms, &query, &snapshot, &Profile::default()Profile::INITIAL, ns_ctx).unwrap_err(),
        TermsServeError::ViewNamespace {
            cap: "notes".to_owned(),
            view: "foreign".to_owned(),
        }
    );
}

#[test]
fn serve_terms_refuses_stale_freshness_proof_and_regressed_position_token() {
    let (terms, snapshot, query) = make_terms(
        FreshnessContract::RequireFreshProof { max_age_ms: 1_000 },
        ReadMode::Live,
    );
    let stale_view = make_view("notes", 2, 10, Some(1_000));
    let stale_ctx = ReadContext {
        view: &stale_view,
        presented: None,
        requested: ReadMode::Live,
        now_secs: 500,
        now_ms: 5_000, // age 4000ms > 1000ms
    };
    assert!(matches!(
        serve_terms(&terms, &query, &snapshot, &Profile::default()Profile::INITIAL, stale_ctx),
        Err(TermsServeError::Freshness(_))
    ));

    // Caller presents a newer position token than the host's view: must refuse.
    let fresh_view = make_view("notes", 2, 10, Some(4_900));
    let newer_token = PositionToken {
        namespace: "notes".to_owned(),
        policy_revision: 3,
        journal_seq: 11,
    };
    let regressed_ctx = ReadContext {
        view: &fresh_view,
        presented: Some(&newer_token),
        requested: ReadMode::OneShot,
        now_secs: 500,
        now_ms: 5_000,
    };
    assert!(matches!(
        serve_terms(&terms, &query, &snapshot, &Profile::default()Profile::INITIAL, regressed_ctx),
        Err(TermsServeError::Freshness(_))
    ));
}

#[test]
fn serve_terms_returns_served_read_with_position_and_complete_flag() {
    let (terms, snapshot, query) = make_terms(
        FreshnessContract::RequireFreshProof { max_age_ms: 1_000 },
        ReadMode::Live,
    );
    let view = make_view("notes", 4, 42, Some(4_500));
    let ctx = ReadContext {
        view: &view,
        presented: None,
        requested: ReadMode::Live,
        now_secs: 500,
        now_ms: 5_000,
    };
    let served = serve_terms(&terms, &query, &snapshot, &Profile::default()Profile::INITIAL, ctx).unwrap();
    assert!(served.complete);
    assert_eq!(served.position.namespace, "notes");
    assert_eq!(served.position.policy_revision, 4);
    assert_eq!(served.position.journal_seq, 42);
}
