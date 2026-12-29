//! Spec-derived table-driven integration tests for `id_core::graph::path_set`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;
use std::collections::HashMap;

use id_core::graph::path_set::{
    GraphPath, MAX_FAN_OUT, MAX_HOPS, MAX_PATHS, PathFailure, PathOutcome, PathSetError,
    PathSetRequest, PathSetResponse, PathSource, merge, resolve,
};
use id_core::graph::term::Term;

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

struct MapSource {
    seq: Cell<u64>,
    step_on_read: u64,
    edges: HashMap<(Term, Term), Result<Vec<Term>, String>>,
}

impl PathSource for MapSource {
    fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
        if self.step_on_read > 0 {
            self.seq.set(self.seq.get() + self.step_on_read);
        }
        match self.edges.get(&(subject.clone(), predicate.clone())) {
            Some(res) => res.clone(),
            None => Ok(Vec::new()),
        }
    }

    fn journal_seq(&self) -> u64 {
        self.seq.get()
    }
}

#[test]
fn path_set_request_validation_bounds_table() {
    assert_eq!(PathSetRequest::new(Vec::new()), Err(PathSetError::Empty));

    let valid_path = GraphPath {
        start: term("a"),
        hops: vec![term("p")],
    };
    assert_eq!(
        PathSetRequest::new(vec![valid_path.clone(); MAX_PATHS + 1]),
        Err(PathSetError::TooManyPaths)
    );

    assert_eq!(
        PathSetRequest::new(vec![GraphPath {
            start: term("a"),
            hops: Vec::new(),
        }]),
        Err(PathSetError::BadHops)
    );
    assert_eq!(
        PathSetRequest::new(vec![GraphPath {
            start: term("a"),
            hops: vec![term("p"); MAX_HOPS + 1],
        }]),
        Err(PathSetError::BadHops)
    );

    let ok = PathSetRequest::new(vec![valid_path]).unwrap();
    assert_eq!(ok.paths().len(), 1);
}

#[test]
fn resolve_multi_hop_caching_isolation_fanout_and_consistency() {
    let mut edges = HashMap::new();
    edges.insert(
        (term("a"), term("p1")),
        Ok(vec![term("b"), term("b"), term("c")]),
    );
    edges.insert((term("b"), term("p2")), Ok(vec![term("d")]));
    edges.insert((term("c"), term("p2")), Ok(vec![term("d"), term("e")]));
    edges.insert((term("bad"), term("p1")), Err("io error".to_owned()));
    edges.insert(
        (term("wide"), term("p1")),
        Ok((0..=MAX_FAN_OUT).map(|i| term(&format!("v{i}"))).collect()),
    );

    let req = PathSetRequest::new(vec![
        GraphPath {
            start: term("a"),
            hops: vec![term("p1"), term("p2")],
        },
        // Shared first hop (a, p1) reuses cache inside the attempt.
        GraphPath {
            start: term("a"),
            hops: vec![term("p1")],
        },
        GraphPath {
            start: term("bad"),
            hops: vec![term("p1")],
        },
        GraphPath {
            start: term("wide"),
            hops: vec![term("p1")],
        },
    ])
    .unwrap();

    let stable = MapSource {
        seq: Cell::new(10),
        step_on_read: 0,
        edges: edges.clone(),
    };
    let resp = resolve(&req, &stable);
    assert!(resp.consistent);
    assert_eq!(resp.as_of_seq, 10);
    assert!(!resp.is_stale(10));
    assert!(resp.is_stale(11));
    assert_eq!(
        resp.outcomes,
        vec![
            PathOutcome::Values(vec![term("d"), term("e")]),
            PathOutcome::Values(vec![term("b"), term("c")]),
            PathOutcome::Failed(PathFailure::Lookup("io error".to_owned())),
            PathOutcome::Failed(PathFailure::FanOut),
        ]
    );

    // Source whose journal moves on every read exhausts MAX_ATTEMPTS and reports consistent=false.
    let moving = MapSource {
        seq: Cell::new(10),
        step_on_read: 1,
        edges,
    };
    let moving_resp = resolve(&req, &moving);
    assert!(!moving_resp.consistent);
    assert!(moving_resp.lookups > resp.lookups);
}

#[test]
fn merge_prefers_success_consistent_and_highest_seq() {
    assert_eq!(merge(&[]), None);

    let r_fail = PathSetResponse {
        as_of_seq: 50,
        outcomes: vec![
            PathOutcome::Failed(PathFailure::Lookup("down".to_owned())),
            PathOutcome::Values(vec![term("new")]),
        ],
        lookups: 2,
        consistent: true,
    };
    let r_inconsistent = PathSetResponse {
        as_of_seq: 40,
        outcomes: vec![
            PathOutcome::Values(vec![term("mixed")]),
            PathOutcome::Values(vec![term("old")]),
        ],
        lookups: 4,
        consistent: false,
    };
    let r_consistent = PathSetResponse {
        as_of_seq: 30,
        outcomes: vec![
            PathOutcome::Values(vec![term("clean")]),
            PathOutcome::Values(vec![term("older")]),
        ],
        lookups: 2,
        consistent: true,
    };

    // Mismatched width returns None.
    let r_short = PathSetResponse {
        as_of_seq: 10,
        outcomes: vec![PathOutcome::Values(vec![term("x")])],
        lookups: 1,
        consistent: true,
    };
    assert_eq!(merge(&[r_fail.clone(), r_short]), None);

    let merged = merge(&[r_fail, r_inconsistent, r_consistent]).unwrap();
    assert_eq!(merged.as_of_seq, 50);
    assert!(merged.consistent);
    assert_eq!(
        merged.outcomes,
        vec![
            PathOutcome::Values(vec![term("clean")]),
            PathOutcome::Values(vec![term("new")]),
        ]
    );
}
