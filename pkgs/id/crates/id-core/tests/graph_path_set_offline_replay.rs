//! Defensive offline-replay verification tests for `id_core::graph::path_set`.
//!
//! Covers request ceiling validation (`MAX_PATHS`, `MAX_HOPS`), torn-read
//! journal-sequence retry and `consistent: false` flagging (`MAX_ATTEMPTS`),
//! `is_stale` boundary checks, multi-host `merge` precedence (success over
//! failure, consistent over higher-sequence inconsistent, highest sequence),
//! `(subject, predicate)` lookup deduplication, per-path failure isolation,
//! and `MAX_FAN_OUT` enforcement.
//!
//! Refs #23395.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;
use std::collections::BTreeMap;

use id_core::graph::path_set::{
    GraphPath, MAX_ATTEMPTS, MAX_FAN_OUT, MAX_HOPS, MAX_PATHS, PathFailure, PathOutcome,
    PathSetError, PathSetRequest, PathSetResponse, PathSource, merge, resolve,
};
use id_core::graph::term::Term;

fn t(label: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: label.as_bytes().to_vec(),
    }
}

#[allow(clippy::type_complexity)] // test mock edge-table type, written once - see #30153
struct MockSource {
    edges: BTreeMap<(Vec<u8>, Vec<u8>), Result<Vec<Term>, String>>,
    seq: Cell<u64>,
    advance_on_reads: Cell<usize>,
}

impl MockSource {
    fn new(seq: u64, advance_on_reads: usize) -> Self {
        Self {
            edges: BTreeMap::new(),
            seq: Cell::new(seq),
            advance_on_reads: Cell::new(advance_on_reads),
        }
    }

    fn insert(&mut self, s: &str, p: &str, objs: Result<Vec<Term>, String>) {
        self.edges
            .insert((s.as_bytes().to_vec(), p.as_bytes().to_vec()), objs);
    }
}

impl PathSource for MockSource {
    fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
        let rem = self.advance_on_reads.get();
        if rem > 0 {
            self.advance_on_reads.set(rem - 1);
            self.seq.set(self.seq.get().saturating_add(1));
        }
        let (Term::Typed { bytes: sb, .. }, Term::Typed { bytes: pb, .. }) = (subject, predicate)
        else {
            return Ok(Vec::new());
        };
        match self.edges.get(&(sb.clone(), pb.clone())) {
            Some(Ok(v)) => Ok(v.clone()),
            Some(Err(e)) => Err(e.clone()),
            None => Ok(Vec::new()),
        }
    }

    fn journal_seq(&self) -> u64 {
        self.seq.get()
    }
}

#[test]
fn request_bounds_reject_empty_too_many_paths_and_bad_hops() {
    assert_eq!(PathSetRequest::new(Vec::new()), Err(PathSetError::Empty));

    let zero_hop = GraphPath {
        start: t("s"),
        hops: Vec::new(),
    };
    assert_eq!(
        PathSetRequest::new(vec![zero_hop]),
        Err(PathSetError::BadHops)
    );

    let max_hop_ok = GraphPath {
        start: t("s"),
        hops: (0..MAX_HOPS).map(|i| t(&format!("p{i}"))).collect(),
    };
    assert!(PathSetRequest::new(vec![max_hop_ok]).is_ok());

    let over_hop = GraphPath {
        start: t("s"),
        hops: (0..=MAX_HOPS).map(|i| t(&format!("p{i}"))).collect(),
    };
    assert_eq!(
        PathSetRequest::new(vec![over_hop]),
        Err(PathSetError::BadHops)
    );

    let exact_paths: Vec<GraphPath> = (0..MAX_PATHS)
        .map(|i| GraphPath {
            start: t(&format!("s{i}")),
            hops: vec![t("p")],
        })
        .collect();
    assert!(PathSetRequest::new(exact_paths.clone()).is_ok());

    let mut over_paths = exact_paths;
    over_paths.push(GraphPath {
        start: t("extra"),
        hops: vec![t("p")],
    });
    assert_eq!(
        PathSetRequest::new(over_paths),
        Err(PathSetError::TooManyPaths)
    );
}

#[test]
fn resolve_retries_on_journal_advance_and_flags_inconsistent_after_max_attempts() {
    let req = PathSetRequest::new(vec![GraphPath {
        start: t("root"),
        hops: vec![t("next")],
    }])
    .expect("valid request");

    // Advances once during attempt 1, then stabilizes on attempt 2.
    let mut recovering = MockSource::new(10, 1);
    recovering.insert("root", "next", Ok(vec![t("leaf")]));
    let resp_ok = resolve(&req, &recovering);
    assert!(resp_ok.consistent);
    assert_eq!(resp_ok.as_of_seq, 11);
    assert_eq!(resp_ok.lookups, 2);
    assert_eq!(resp_ok.outcomes, vec![PathOutcome::Values(vec![t("leaf")])]);

    // Advances on every lookup across all MAX_ATTEMPTS -> must report consistent: false.
    let mut torn = MockSource::new(20, MAX_ATTEMPTS + 4);
    torn.insert("root", "next", Ok(vec![t("leaf")]));
    let resp_torn = resolve(&req, &torn);
    assert!(!resp_torn.consistent);
    assert_eq!(resp_torn.as_of_seq, 21);
    assert_eq!(resp_torn.lookups, MAX_ATTEMPTS);
}

#[test]
fn is_stale_checks_strict_journal_sequence_boundary() {
    let resp = PathSetResponse {
        as_of_seq: 42,
        outcomes: vec![PathOutcome::Values(Vec::new())],
        lookups: 1,
        consistent: true,
    };
    assert!(!resp.is_stale(0));
    assert!(!resp.is_stale(42));
    assert!(resp.is_stale(43));
    assert!(resp.is_stale(u64::MAX));
}

#[test]
fn merge_prefers_success_and_consistent_over_higher_inconsistent_seq() {
    assert_eq!(merge(&[]), None);

    let r1 = PathSetResponse {
        as_of_seq: 10,
        outcomes: vec![
            PathOutcome::Values(vec![t("v10")]),
            PathOutcome::Failed(PathFailure::Lookup("offline".to_owned())),
        ],
        lookups: 2,
        consistent: true,
    };
    let r2 = PathSetResponse {
        as_of_seq: 99,
        outcomes: vec![
            PathOutcome::Values(vec![t("v99-torn")]),
            PathOutcome::Values(vec![t("p2-torn")]),
        ],
        lookups: 3,
        consistent: false,
    };
    let wrong_width = PathSetResponse {
        as_of_seq: 50,
        outcomes: vec![PathOutcome::Values(vec![t("only-one")])],
        lookups: 1,
        consistent: true,
    };

    assert_eq!(merge(&[r1.clone(), wrong_width]), None);

    let merged = merge(&[r1, r2]).expect("matching widths merge");
    // Path 0 picks consistent seq 10 over inconsistent seq 99.
    assert_eq!(merged.outcomes[0], PathOutcome::Values(vec![t("v10")]));
    // Path 1 picks inconsistent success over consistent failure -> merged.consistent becomes false.
    assert_eq!(merged.outcomes[1], PathOutcome::Values(vec![t("p2-torn")]));
    assert!(!merged.consistent);
    assert_eq!(merged.as_of_seq, 99);
    assert_eq!(merged.lookups, 5);
}

#[test]
fn resolve_deduplicates_lookups_and_isolates_per_path_failures() {
    let mut src = MockSource::new(5, 0);
    src.insert("shared", "p", Ok(vec![t("mid")]));
    src.insert("mid", "ok", Ok(vec![t("good")]));
    src.insert("mid", "bad", Err("io timeout".to_owned()));

    let req = PathSetRequest::new(vec![
        GraphPath {
            start: t("shared"),
            hops: vec![t("p"), t("bad")],
        },
        GraphPath {
            start: t("shared"),
            hops: vec![t("p"), t("ok")],
        },
    ])
    .expect("valid request");

    let resp = resolve(&req, &src);
    assert!(resp.consistent);
    // 3 distinct (subject, predicate) pairs instead of 4.
    assert_eq!(resp.lookups, 3);
    assert_eq!(
        resp.outcomes[0],
        PathOutcome::Failed(PathFailure::Lookup("io timeout".to_owned()))
    );
    assert_eq!(resp.outcomes[1], PathOutcome::Values(vec![t("good")]));
}

#[test]
fn resolve_enforces_max_fan_out_ceiling_per_path() {
    let mut src = MockSource::new(7, 0);
    let exact: Vec<Term> = (0..MAX_FAN_OUT).map(|i| t(&format!("o{i}"))).collect();
    let mut over = exact.clone();
    over.push(t("overflow"));

    src.insert("ok_root", "rel", Ok(exact));
    src.insert("wide_root", "rel", Ok(over));

    let req = PathSetRequest::new(vec![
        GraphPath {
            start: t("wide_root"),
            hops: vec![t("rel")],
        },
        GraphPath {
            start: t("ok_root"),
            hops: vec![t("rel")],
        },
    ])
    .expect("valid request");

    let resp = resolve(&req, &src);
    assert!(resp.consistent);
    assert_eq!(resp.outcomes[0], PathOutcome::Failed(PathFailure::FanOut));
    match &resp.outcomes[1] {
        PathOutcome::Values(vals) => assert_eq!(vals.len(), MAX_FAN_OUT),
        other => panic!("expected MAX_FAN_OUT values, got {other:?}"),
    }
}
