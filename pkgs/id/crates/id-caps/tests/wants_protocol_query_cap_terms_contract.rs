//! Contract tests locking `id_caps::query_cap_terms` (IDEA-0500 slice 3)
//! read-term invariants, monotone attenuation, pre-engine check precedence,
//! and freshness/revocation-rollback enforcement alongside `WANTS_PROTOCOL.md`.
//!
//! Refs #20792, #20785.

use std::error::Error;

use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::{
    FreshnessContract, FreshnessRefusal, PolicyView, PositionToken,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn check_eq<T: PartialEq + std::fmt::Debug>(
    actual: &T,
    expected: &T,
    context: &str,
) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn check_true(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn test_graph(id_byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([id_byte; 32])
}

fn test_snapshot() -> Snapshot {
    let make_assertion = |graph_id: u8, record_id: u8| StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [record_id; 32],
        )),
        index: 0,
        graph: test_graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![make_assertion(7, 1), make_assertion(8, 2)])
}

fn test_query() -> Result<Query, String> {
    let subject = Variable::new("s").map_err(|err| format!("Variable::new failed: {err}"))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(test_graph(7)),
            subject: Some(TermPattern::Var(subject.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![subject],
        limit: None,
        cursor: None,
    })
}

fn build_terms(
    freshness: FreshnessContract,
    mode: ReadMode,
    expires_at: u64,
) -> Result<(QueryCapTerms, Snapshot, Query), String> {
    let snapshot = test_snapshot();
    let query = test_query()?;
    let cap = QueryCap::issue_for_snapshot(test_graph(7), &query, &snapshot, expires_at);
    Ok((
        QueryCapTerms::new(cap, "notes", freshness, mode),
        snapshot,
        query,
    ))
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
fn read_mode_covers_and_freshness_narrows_partial_order_contract() -> Result<(), String> {
    check_true(
        ReadMode::Live.covers(ReadMode::Live),
        "Live grant must cover Live request",
    )?;
    check_true(
        ReadMode::Live.covers(ReadMode::OneShot),
        "Live grant must cover OneShot request",
    )?;
    check_true(
        ReadMode::OneShot.covers(ReadMode::OneShot),
        "OneShot grant must cover OneShot request",
    )?;
    check_true(
        !ReadMode::OneShot.covers(ReadMode::Live),
        "OneShot grant must not cover Live request",
    )?;

    let serve_and_name = FreshnessContract::ServeAndName;
    let zero_age = FreshnessContract::RequireFreshProof { max_age_ms: 0 };
    let tight = FreshnessContract::RequireFreshProof { max_age_ms: 500 };
    let loose = FreshnessContract::RequireFreshProof { max_age_ms: 5_000 };

    check_true(
        freshness_narrows(serve_and_name, serve_and_name),
        "ServeAndName narrows ServeAndName",
    )?;
    check_true(
        freshness_narrows(tight, serve_and_name),
        "RequireFreshProof narrows ServeAndName",
    )?;
    check_true(
        freshness_narrows(zero_age, tight),
        "zero max_age_ms narrows positive max_age_ms",
    )?;
    check_true(
        freshness_narrows(tight, tight),
        "equal max_age_ms narrows itself",
    )?;
    check_true(
        freshness_narrows(tight, loose),
        "smaller max_age_ms narrows larger max_age_ms",
    )?;
    check_true(
        !freshness_narrows(loose, tight),
        "larger max_age_ms must not narrow smaller max_age_ms",
    )?;
    check_true(
        !freshness_narrows(serve_and_name, loose),
        "ServeAndName must not narrow RequireFreshProof",
    )?;

    Ok(())
}

#[test]
fn attenuation_enforces_monotone_narrowing_and_preserves_namespace() -> Result<(), String> {
    let parent_freshness = FreshnessContract::RequireFreshProof { max_age_ms: 5_000 };
    let (parent, _, _) = build_terms(parent_freshness, ReadMode::Live, 1_000)?;

    let unchanged = parent
        .attenuate(Narrowing::default())
        .map_err(|err| format!("default narrowing should succeed: {err}"))?;
    check_eq(&unchanged, &parent, "default Narrowing must be identity")?;

    let narrowed_freshness = FreshnessContract::RequireFreshProof { max_age_ms: 1_000 };
    let narrowed = parent
        .attenuate(Narrowing {
            expires_at: Some(800),
            freshness: Some(narrowed_freshness),
            mode: Some(ReadMode::OneShot),
        })
        .map_err(|err| format!("valid monotone narrowing should succeed: {err}"))?;
    check_eq(&narrowed.cap.expires_at, &800u64, "narrowed expires_at")?;
    check_eq(
        &narrowed.namespace,
        &"notes".to_owned(),
        "preserved namespace",
    )?;
    check_eq(
        &narrowed.freshness,
        &narrowed_freshness,
        "narrowed freshness",
    )?;
    check_eq(&narrowed.mode, &ReadMode::OneShot, "narrowed mode")?;

    let wider_expiry = narrowed.attenuate(Narrowing {
        expires_at: Some(900),
        ..Narrowing::default()
    });
    check_true(
        matches!(wider_expiry, Err(TermsAttenuateError::Expiry(_))),
        "extending expiry must fail with TermsAttenuateError::Expiry",
    )?;

    let looser_proof = narrowed.attenuate(Narrowing {
        freshness: Some(FreshnessContract::RequireFreshProof { max_age_ms: 2_000 }),
        ..Narrowing::default()
    });
    check_eq(
        &looser_proof,
        &Err(TermsAttenuateError::LooserFreshness {
            parent: narrowed_freshness,
            requested: FreshnessContract::RequireFreshProof { max_age_ms: 2_000 },
        }),
        "increasing max_age_ms must fail with LooserFreshness",
    )?;

    let looser_serve_and_name = narrowed.attenuate(Narrowing {
        freshness: Some(FreshnessContract::ServeAndName),
        ..Narrowing::default()
    });
    check_eq(
        &looser_serve_and_name,
        &Err(TermsAttenuateError::LooserFreshness {
            parent: narrowed_freshness,
            requested: FreshnessContract::ServeAndName,
        }),
        "loosening RequireFreshProof to ServeAndName must fail with LooserFreshness",
    )?;

    let wider_mode = narrowed.attenuate(Narrowing {
        mode: Some(ReadMode::Live),
        ..Narrowing::default()
    });
    check_eq(
        &wider_mode,
        &Err(TermsAttenuateError::WiderMode),
        "widening OneShot to Live must fail with WiderMode",
    )?;

    Ok(())
}

#[test]
fn serve_terms_returns_position_token_and_completeness_for_valid_reads() -> Result<(), String> {
    let (live_terms, snapshot, query) = build_terms(
        FreshnessContract::RequireFreshProof { max_age_ms: 2_000 },
        ReadMode::Live,
        1_000,
    )?;
    let view = make_view("notes", 12, 120, Some(9_000));

    for requested in [ReadMode::OneShot, ReadMode::Live] {
        let served = serve_terms(
            &live_terms,
            &query,
            &snapshot,
            &Profile::INITIAL,
            ReadContext {
                view: &view,
                presented: None,
                requested,
                now_secs: 500,
                now_ms: 10_000,
            },
        )
        .map_err(|err| format!("valid {requested:?} read failed: {err}"))?;
        check_eq(&served.page.rows.len(), &1usize, "served.page.rows.len()")?;
        check_true(
            served.complete,
            "served.complete must be true on single page",
        )?;
        check_eq(
            &served.position,
            &view.position(),
            "served.position must match view.position()",
        )?;
    }

    Ok(())
}

#[test]
fn serve_terms_enforces_strict_pre_engine_check_precedence() -> Result<(), String> {
    let (terms, snapshot, query) = build_terms(
        FreshnessContract::RequireFreshProof { max_age_ms: 1_000 },
        ReadMode::OneShot,
        1_000,
    )?;
    let wrong_ns_stale_view = make_view("mail", 1, 1, Some(1_000));
    let right_ns_stale_view = make_view("notes", 1, 1, Some(1_000));

    // 1. Expiry beats mode, namespace, and freshness.
    let err_expired = serve_terms(
        &terms,
        &query,
        &snapshot,
        &Profile::INITIAL,
        ReadContext {
            view: &wrong_ns_stale_view,
            presented: None,
            requested: ReadMode::Live,
            now_secs: 1_000,
            now_ms: 10_000,
        },
    );
    check_eq(
        &err_expired.err(),
        &Some(TermsServeError::Cap(ServeError::Expired)),
        "expiry check must precede mode, namespace, and freshness",
    )?;

    // 2. Mode beats namespace and freshness.
    let err_mode = serve_terms(
        &terms,
        &query,
        &snapshot,
        &Profile::INITIAL,
        ReadContext {
            view: &wrong_ns_stale_view,
            presented: None,
            requested: ReadMode::Live,
            now_secs: 500,
            now_ms: 10_000,
        },
    );
    check_eq(
        &err_mode.err(),
        &Some(TermsServeError::LiveNotGranted),
        "mode check must precede namespace and freshness",
    )?;

    // 3. Namespace beats freshness.
    let err_ns = serve_terms(
        &terms,
        &query,
        &snapshot,
        &Profile::INITIAL,
        ReadContext {
            view: &wrong_ns_stale_view,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms: 10_000,
        },
    );
    check_eq(
        &err_ns.err(),
        &Some(TermsServeError::ViewNamespace {
            cap: "notes".to_owned(),
            view: "mail".to_owned(),
        }),
        "namespace check must precede freshness",
    )?;

    // 4. Freshness runs when expiry, mode, and namespace pass.
    let err_fresh = serve_terms(
        &terms,
        &query,
        &snapshot,
        &Profile::INITIAL,
        ReadContext {
            view: &right_ns_stale_view,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms: 10_000,
        },
    );
    check_eq(
        &err_fresh.err(),
        &Some(TermsServeError::Freshness(FreshnessRefusal::StaleProof {
            age_ms: Some(9_000),
            max_age_ms: 1_000,
        })),
        "freshness check must refuse stale proof after namespace passes",
    )?;

    Ok(())
}

#[test]
fn serve_terms_blocks_stale_views_and_revocation_rollbacks() -> Result<(), String> {
    let (terms, snapshot, query) = build_terms(
        FreshnessContract::RequireFreshProof { max_age_ms: 1_000 },
        ReadMode::OneShot,
        1_000,
    )?;

    // Unconfirmed view under RequireFreshProof -> StaleProof { age_ms: None, .. }.
    let unconfirmed = make_view("notes", 5, 50, None);
    let err_unconfirmed = serve_terms(
        &terms,
        &query,
        &snapshot,
        &Profile::INITIAL,
        ReadContext {
            view: &unconfirmed,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms: 10_000,
        },
    );
    check_eq(
        &err_unconfirmed.err(),
        &Some(TermsServeError::Freshness(FreshnessRefusal::StaleProof {
            age_ms: None,
            max_age_ms: 1_000,
        })),
        "unconfirmed view must be refused under RequireFreshProof",
    )?;

    // Caller presenting a newer PositionToken cannot be rolled back to an older view.
    let seen_revocation = PositionToken {
        namespace: "notes".to_owned(),
        policy_revision: 6,
        journal_seq: 51,
    };
    let older_but_fresh = make_view("notes", 5, 50, Some(9_500));
    let err_behind = serve_terms(
        &terms,
        &query,
        &snapshot,
        &Profile::INITIAL,
        ReadContext {
            view: &older_but_fresh,
            presented: Some(&seen_revocation),
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms: 10_000,
        },
    );
    check_true(
        matches!(
            err_behind,
            Err(TermsServeError::Freshness(
                FreshnessRefusal::BehindToken { .. }
            ))
        ),
        "view behind caller PositionToken must be refused with BehindToken",
    )?;

    // Exact boundary confirmation (age_ms == max_age_ms) at caught-up position succeeds.
    let caught_up_boundary = make_view("notes", 6, 51, Some(9_000));
    let served = serve_terms(
        &terms,
        &query,
        &snapshot,
        &Profile::INITIAL,
        ReadContext {
            view: &caught_up_boundary,
            presented: Some(&seen_revocation),
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms: 10_000,
        },
    )
    .map_err(|err| format!("caught-up boundary read should succeed: {err}"))?;
    check_eq(
        &served.position,
        &seen_revocation,
        "served position must equal caught-up PositionToken",
    )?;

    Ok(())
}

#[test]
fn terms_error_display_and_std_error_contract() -> Result<(), String> {
    let attenuate_errors: Vec<Box<dyn Error>> = vec![
        Box::new(TermsAttenuateError::WiderMode),
        Box::new(TermsAttenuateError::LooserFreshness {
            parent: FreshnessContract::RequireFreshProof { max_age_ms: 100 },
            requested: FreshnessContract::ServeAndName,
        }),
    ];
    for err in attenuate_errors {
        check_true(
            !err.to_string().is_empty(),
            "TermsAttenuateError Display must be non-empty",
        )?;
    }

    let serve_errors: Vec<Box<dyn Error>> = vec![
        Box::new(TermsServeError::Cap(ServeError::Expired)),
        Box::new(TermsServeError::LiveNotGranted),
        Box::new(TermsServeError::ViewNamespace {
            cap: "notes".to_owned(),
            view: "mail".to_owned(),
        }),
        Box::new(TermsServeError::Freshness(FreshnessRefusal::StaleProof {
            age_ms: None,
            max_age_ms: 1_000,
        })),
    ];
    for err in serve_errors {
        check_true(
            !err.to_string().is_empty(),
            "TermsServeError Display must be non-empty",
        )?;
    }

    Ok(())
}
