//! Defensive offline-replay verification tests for `id_core::graph::read_audit`.
//!
//! Threat model (Refs #22904):
//! - Delegated graph reads replayed across journal positions or hosts must be
//!   accurately attributed per `(grant, holder, host, subject, predicate)` with
//!   exact `journal_seq` positions.
//! - Failed lookups must still be audited and counted in `Exercised::failed`
//!   so probing attacks cannot hide behind errors.
//! - Bounded audit buffers must honestly track `evicted()` across FIFO drops
//!   and `forget_grant` calls so truncated audit records never appear complete.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::collections::BTreeSet;

use id_core::graph::path_set::{GraphPath, PathSetRequest, PathSource, resolve};
use id_core::graph::read_audit::{AuditedSource, ReadAudit, ReadEntry, ReadResult};
use id_core::graph::term::Term;

const GRANT_A: [u8; 32] = [0x11; 32];
const GRANT_B: [u8; 32] = [0x22; 32];
const HOLDER_A: [u8; 32] = [0xA1; 32];
const HOLDER_B: [u8; 32] = [0xB2; 32];

fn term(label: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: label.as_bytes().to_vec(),
    }
}

struct MockStore {
    triples: Vec<(Term, Term, Term)>,
    fail_subject: Option<Term>,
    seq: Cell<u64>,
}

impl MockStore {
    fn new(seq: u64) -> Self {
        Self {
            triples: [
                ("alice", "follows", "bob"),
                ("alice", "follows", "carol"),
                ("bob", "name", "Bob"),
                ("carol", "name", "Carol"),
            ]
            .iter()
            .map(|(s, p, o)| (term(s), term(p), term(o)))
            .collect(),
            fail_subject: None,
            seq: Cell::new(seq),
        }
    }
}

impl PathSource for MockStore {
    fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
        if self.fail_subject.as_ref() == Some(subject) {
            return Err("store unavailable".to_owned());
        }
        Ok(self
            .triples
            .iter()
            .filter(|(s, p, _)| s == subject && p == predicate)
            .map(|(_, _, o)| o.clone())
            .collect())
    }

    fn journal_seq(&self) -> u64 {
        self.seq.get()
    }
}

fn make_entry(
    grant: [u8; 32],
    holder: [u8; 32],
    host: &str,
    subject: &str,
    predicate: &str,
    journal_seq: u64,
    result: ReadResult,
) -> ReadEntry {
    ReadEntry {
        grant,
        holder,
        host: host.to_owned(),
        subject: term(subject),
        predicate: term(predicate),
        journal_seq,
        result,
    }
}

#[test]
fn audited_source_deduplicates_lookups_and_records_journal_seq() {
    let store = MockStore::new(42);
    let mut audit = ReadAudit::default();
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

    {
        let audited = AuditedSource::new(&store, GRANT_A, HOLDER_A, "host-1", &mut audit);
        let resp = resolve(&req, &audited);
        assert_eq!(resp.as_of_seq, 42);
        // Distinct pairs: (alice, follows), (bob, name), (carol, name).
        assert_eq!(resp.lookups, 3);
    }

    assert_eq!(audit.len(), 3);
    assert_eq!(audit.evicted(), 0);
    assert!(
        audit
            .entries()
            .all(|e| e.journal_seq == 42 && e.host == "host-1")
    );
    assert_eq!(audit.exercised(&GRANT_A).len(), 3);
}

#[test]
fn failed_lookup_is_audited_and_counted_in_exercised() {
    let mut store = MockStore::new(99);
    store.fail_subject = Some(term("bob"));
    let mut audit = ReadAudit::default();
    let req = PathSetRequest::new(vec![GraphPath {
        start: term("alice"),
        hops: vec![term("follows"), term("name")],
    }])
    .unwrap();

    {
        let audited = AuditedSource::new(&store, GRANT_A, HOLDER_A, "host-fail", &mut audit);
        let _resp = resolve(&req, &audited);
    }

    let exercised = audit.exercised(&GRANT_A);
    let bob_group = exercised
        .iter()
        .find(|g| g.subject == term("bob") && g.predicate == term("name"))
        .unwrap();
    assert_eq!(bob_group.reads, 1);
    assert_eq!(bob_group.failed, 1);
    assert_eq!(bob_group.positions, BTreeSet::from([99]));
}

#[test]
fn bounded_ring_buffer_tracks_evictions_and_forget_preserves_evicted_count() {
    // Zero capacity clamps to 1.
    let mut tiny = ReadAudit::with_capacity(0);
    tiny.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "h1",
        "s1",
        "p",
        1,
        ReadResult::Answered(1),
    ));
    tiny.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "h1",
        "s2",
        "p",
        2,
        ReadResult::Answered(1),
    ));
    assert_eq!(tiny.len(), 1);
    assert_eq!(tiny.evicted(), 1);

    let mut audit = ReadAudit::with_capacity(2);
    audit.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "h1",
        "a",
        "p",
        10,
        ReadResult::Answered(1),
    ));
    audit.record(make_entry(
        GRANT_B,
        HOLDER_B,
        "h1",
        "b",
        "p",
        20,
        ReadResult::Answered(2),
    ));
    audit.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "h1",
        "c",
        "p",
        30,
        ReadResult::Failed,
    ));

    assert_eq!(audit.len(), 2);
    assert_eq!(audit.evicted(), 1);
    let seqs: Vec<u64> = audit.entries().map(|e| e.journal_seq).collect();
    assert_eq!(seqs, vec![20, 30]);

    // Forgetting GRANT_A drops its entry but never resets `evicted()`.
    assert_eq!(audit.forget_grant(&GRANT_A), 1);
    assert_eq!(audit.len(), 1);
    assert_eq!(audit.evicted(), 1);
    assert_eq!(audit.for_grant(&GRANT_A).count(), 0);
    assert_eq!(audit.for_grant(&GRANT_B).count(), 1);
}

#[test]
fn exercised_groups_by_host_and_pair_across_replayed_journal_sequences() {
    let mut audit = ReadAudit::default();
    audit.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "host-a",
        "alice",
        "follows",
        10,
        ReadResult::Answered(2),
    ));
    audit.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "host-b",
        "alice",
        "follows",
        12,
        ReadResult::Answered(2),
    ));
    audit.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "host-a",
        "alice",
        "follows",
        5,
        ReadResult::Failed,
    ));
    audit.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "host-a",
        "alice",
        "follows",
        10,
        ReadResult::Answered(3),
    ));

    let groups = audit.exercised(&GRANT_A);
    assert_eq!(groups.len(), 2);

    assert_eq!(groups[0].host, "host-a");
    assert_eq!(groups[0].reads, 3);
    assert_eq!(groups[0].failed, 1);
    assert_eq!(groups[0].positions, BTreeSet::from([5, 10]));

    assert_eq!(groups[1].host, "host-b");
    assert_eq!(groups[1].reads, 1);
    assert_eq!(groups[1].failed, 0);
    assert_eq!(groups[1].positions, BTreeSet::from([12]));
}

#[test]
fn grant_and_holder_queries_isolate_distinct_principals() {
    let mut audit = ReadAudit::default();
    audit.record(make_entry(
        GRANT_A,
        HOLDER_A,
        "h1",
        "s1",
        "p1",
        1,
        ReadResult::Answered(1),
    ));
    audit.record(make_entry(
        GRANT_B,
        HOLDER_A,
        "h1",
        "s2",
        "p2",
        2,
        ReadResult::Answered(1),
    ));
    audit.record(make_entry(
        GRANT_B,
        HOLDER_B,
        "h2",
        "s3",
        "p3",
        3,
        ReadResult::Failed,
    ));

    assert_eq!(audit.for_grant(&GRANT_A).count(), 1);
    assert_eq!(audit.for_grant(&GRANT_B).count(), 2);
    assert_eq!(audit.for_holder(&HOLDER_A).count(), 2);
    assert_eq!(audit.for_holder(&HOLDER_B).count(), 1);
    assert_eq!(audit.forget_grant(&GRANT_A), 1);
    assert_eq!(audit.for_holder(&HOLDER_A).count(), 1);
    assert_eq!(audit.forget_grant(&GRANT_A), 0);
}

// ---- fix-forward r11 content-compare union (published/offline-replay-graph-read-audit-20261225-131126z-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn audited_source_deduplicates_lookups_and_records_journal_seq_cc11() {
    let store = MockStore::new(42);
    let mut audit = ReadAudit::default();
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

    {
        let audited = AuditedSource::new(&store, GRANT_A, HOLDER_A, "host-1", &mut audit);
        let resp = resolve(&req, &audited);
        assert_eq!(resp.as_of_seq, 42);
        // Distinct pairs: (alice, follows), (bob, name), (carol, name).
        assert_eq!(resp.lookups, 3);
    }

    assert_eq!(audit.len(), 3);
    assert_eq!(audit.evicted(), 0);
    assert!(
        audit
            .entries()
            .all(|e| e.journal_seq == 42 && e.host == "host-1")
    );
    assert_eq!(audit.exercised(&GRANT_A).len(), 3);
}
