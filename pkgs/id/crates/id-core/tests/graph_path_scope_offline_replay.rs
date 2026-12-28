//! Defensive offline-replay verification tests for `id_core::graph::path_scope`.
//!
//! Threat model (Refs #22904):
//! - Under `HiddenHops::Invisible`, two stores differing only in denied graphs
//!   must produce byte-identical `PathSetResponse` values (paired-world
//!   non-interference, NI-1), including `lookups` count and fan-out limits.
//! - Under `HiddenHops::OpaqueStubs`, withheld counts are recorded per lookup
//!   without exposing hidden object values or following hidden hops.
//! - Narrowing `GraphReadPolicy` across replayed reads must immediately drop
//!   newly denied graphs from results.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::path_scope::{GraphPathSource, HiddenHops, OpaqueStub, ScopedSource};
use id_core::graph::path_set::{GraphPath, MAX_FAN_OUT, PathOutcome, PathSetRequest, resolve};
use id_core::graph::query::GraphReadPolicy;
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;

const PUBLIC_GRAPH: [u8; 32] = [0x01; 32];
const TEAM_GRAPH: [u8; 32] = [0x02; 32];
const SECRET_GRAPH: [u8; 32] = [0xFF; 32];

fn term(text: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: text.as_bytes().to_vec(),
    }
}

struct SetPolicy(BTreeSet<[u8; 32]>);

impl GraphReadPolicy for SetPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.0.contains(graph.as_bytes())
    }
}

#[derive(Clone)]
struct MemGraphStore {
    triples: Vec<(Term, Term, Term, [u8; 32])>,
    seq: u64,
}

impl MemGraphStore {
    fn new(seq: u64, triples: &[(&str, &str, &str, [u8; 32])]) -> Self {
        Self {
            triples: triples
                .iter()
                .map(|(s, p, o, g)| (term(s), term(p), term(o), *g))
                .collect(),
            seq,
        }
    }
}

impl GraphPathSource for MemGraphStore {
    fn objects_in(
        &self,
        subject: &Term,
        predicate: &Term,
    ) -> Result<Vec<(Term, LogicalGraphId)>, String> {
        Ok(self
            .triples
            .iter()
            .filter(|(s, p, _, _)| s == subject && p == predicate)
            .map(|(_, _, o, g)| (o.clone(), LogicalGraphId::new(*g)))
            .collect())
    }

    fn journal_seq(&self) -> u64 {
        self.seq
    }
}

#[test]
fn invisible_mode_satisfies_paired_world_non_interference() {
    let policy = SetPolicy(BTreeSet::from([PUBLIC_GRAPH]));
    let req = PathSetRequest::new(vec![
        GraphPath {
            start: term("alice"),
            hops: vec![term("follows"), term("name")],
        },
        GraphPath {
            start: term("alice"),
            hops: vec![term("follows")],
        },
    ])
    .unwrap();

    let world_clean = MemGraphStore::new(
        17,
        &[
            ("alice", "follows", "bob", PUBLIC_GRAPH),
            ("bob", "name", "Bob", PUBLIC_GRAPH),
        ],
    );
    let world_with_secrets = MemGraphStore::new(
        17,
        &[
            ("alice", "follows", "bob", PUBLIC_GRAPH),
            ("bob", "name", "Bob", PUBLIC_GRAPH),
            ("alice", "follows", "eve", SECRET_GRAPH),
            ("eve", "name", "Eve", PUBLIC_GRAPH),
            ("bob", "name", "SecretAlias", SECRET_GRAPH),
        ],
    );

    let s1 = ScopedSource::new(&world_clean, &policy, HiddenHops::Invisible);
    let s2 = ScopedSource::new(&world_with_secrets, &policy, HiddenHops::Invisible);
    let r1 = resolve(&req, &s1);
    let r2 = resolve(&req, &s2);

    assert_eq!(r1, r2);
    assert!(s1.stubs().is_empty());
    assert!(s2.stubs().is_empty());
}

#[test]
fn hidden_objects_never_trigger_fan_out_failure_or_extra_lookups() {
    let policy = SetPolicy(BTreeSet::from([PUBLIC_GRAPH]));
    let mut store = MemGraphStore::new(25, &[("root", "edge", "visible_1", PUBLIC_GRAPH)]);

    // Inject MAX_FAN_OUT + 50 denied triples under SECRET_GRAPH.
    for i in 0..(MAX_FAN_OUT + 50) {
        store.triples.push((
            term("root"),
            term("edge"),
            term(&format!("hidden_{i}")),
            SECRET_GRAPH,
        ));
    }

    let req = PathSetRequest::new(vec![GraphPath {
        start: term("root"),
        hops: vec![term("edge")],
    }])
    .unwrap();

    let scoped = ScopedSource::new(&store, &policy, HiddenHops::Invisible);
    let resp = resolve(&req, &scoped);
    assert_eq!(resp.lookups, 1);
    assert_eq!(
        resp.outcomes,
        vec![PathOutcome::Values(vec![term("visible_1")])]
    );
}

#[test]
fn opaque_stubs_count_withheld_objects_without_exposing_values() {
    let policy = SetPolicy(BTreeSet::from([PUBLIC_GRAPH]));
    let store = MemGraphStore::new(
        30,
        &[
            ("alice", "follows", "bob", PUBLIC_GRAPH),
            ("alice", "follows", "hidden_1", SECRET_GRAPH),
            ("alice", "follows", "hidden_2", TEAM_GRAPH),
            ("bob", "name", "Bob", PUBLIC_GRAPH),
            ("hidden_1", "name", "ShouldNotBeLookedUp", PUBLIC_GRAPH),
        ],
    );
    let req = PathSetRequest::new(vec![GraphPath {
        start: term("alice"),
        hops: vec![term("follows"), term("name")],
    }])
    .unwrap();

    let scoped = ScopedSource::new(&store, &policy, HiddenHops::OpaqueStubs);
    let resp = resolve(&req, &scoped);

    // Only Bob's name is returned; hidden_1 is never traversed as a next hop.
    assert_eq!(resp.outcomes, vec![PathOutcome::Values(vec![term("Bob")])]);
    assert_eq!(resp.lookups, 2);
    assert_eq!(
        scoped.stubs(),
        vec![OpaqueStub {
            subject: term("alice"),
            predicate: term("follows"),
            withheld: 2,
        }]
    );
}

#[test]
fn policy_narrowing_between_replays_drops_newly_denied_graphs() {
    let store = MemGraphStore::new(
        40,
        &[
            ("alice", "member", "public_room", PUBLIC_GRAPH),
            ("alice", "member", "team_room", TEAM_GRAPH),
        ],
    );
    let req = PathSetRequest::new(vec![GraphPath {
        start: term("alice"),
        hops: vec![term("member")],
    }])
    .unwrap();

    let broad = SetPolicy(BTreeSet::from([PUBLIC_GRAPH, TEAM_GRAPH]));
    let r_broad = resolve(
        &req,
        &ScopedSource::new(&store, &broad, HiddenHops::Invisible),
    );
    assert_eq!(
        r_broad.outcomes,
        vec![PathOutcome::Values(vec![
            term("public_room"),
            term("team_room"),
        ])]
    );

    let narrow = SetPolicy(BTreeSet::from([PUBLIC_GRAPH]));
    let r_narrow = resolve(
        &req,
        &ScopedSource::new(&store, &narrow, HiddenHops::Invisible),
    );
    assert_eq!(
        r_narrow.outcomes,
        vec![PathOutcome::Values(vec![term("public_room")])]
    );
}
