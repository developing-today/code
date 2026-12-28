#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::read_audit`.
//!
//! Covers default capacity, capacity clamping, ring-buffer FIFO eviction
//! accounting, grant/holder filtering, `exercised` grouping and journal
//! position aggregation, `forget_grant` retention semantics, and
//! `AuditedSource` delegation over a `PathSource`.

use std::cell::Cell;
use std::collections::BTreeSet;

use id_core::graph::path_set::PathSource;
use id_core::graph::read_audit::{
    AuditedSource, DEFAULT_CAPACITY, Exercised, ReadAudit, ReadEntry, ReadResult,
};
use id_core::graph::term::Term;

const GRANT_A: [u8; 32] = [0x11; 32];
const GRANT_B: [u8; 32] = [0x22; 32];
const HOLDER_1: [u8; 32] = [0xA1; 32];
const HOLDER_2: [u8; 32] = [0xB2; 32];

fn term(label: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: label.as_bytes().to_vec(),
    }
}

fn entry(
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
fn spec_table_capacity_and_eviction_accounting() {
    struct Case {
        name: &'static str,
        requested_cap: usize,
        insert_count: usize,
        expected_len: usize,
        expected_evicted: u64,
        expected_first_seq: u64,
    }

    let cases = [
        Case {
            name: "zero_capacity_clamps_to_one",
            requested_cap: 0,
            insert_count: 3,
            expected_len: 1,
            expected_evicted: 2,
            expected_first_seq: 3,
        },
        Case {
            name: "exact_capacity_no_eviction",
            requested_cap: 3,
            insert_count: 3,
            expected_len: 3,
            expected_evicted: 0,
            expected_first_seq: 1,
        },
        Case {
            name: "overflow_evicts_oldest_fifo",
            requested_cap: 2,
            insert_count: 5,
            expected_len: 2,
            expected_evicted: 3,
            expected_first_seq: 4,
        },
    ];

    assert_eq!(DEFAULT_CAPACITY, 4096);
    let default_audit = ReadAudit::default();
    assert!(default_audit.is_empty());
    assert_eq!(default_audit.len(), 0);
    assert_eq!(default_audit.evicted(), 0);

    for case in cases {
        let mut audit = ReadAudit::with_capacity(case.requested_cap);
        for seq in 1..=(case.insert_count as u64) {
            audit.record(entry(
                GRANT_A,
                HOLDER_1,
                "host-a",
                "sub",
                "pred",
                seq,
                ReadResult::Answered(1),
            ));
        }
        assert_eq!(audit.len(), case.expected_len, "case {}", case.name);
        assert_eq!(
            audit.evicted(),
            case.expected_evicted,
            "case {}",
            case.name
        );
        let first_seq = audit.entries().next().unwrap().journal_seq;
        assert_eq!(first_seq, case.expected_first_seq, "case {}", case.name);
    }
}

#[test]
fn spec_table_filtering_exercised_grouping_and_forget_grant() {
    let mut audit = ReadAudit::with_capacity(16);
    audit.record(entry(
        GRANT_A,
        HOLDER_1,
        "host-1",
        "alice",
        "knows",
        10,
        ReadResult::Answered(2),
    ));
    audit.record(entry(
        GRANT_B,
        HOLDER_1,
        "host-1",
        "bob",
        "knows",
        11,
        ReadResult::Answered(1),
    ));
    audit.record(entry(
        GRANT_A,
        HOLDER_2,
        "host-1",
        "alice",
        "knows",
        12,
        ReadResult::Failed,
    ));
    audit.record(entry(
        GRANT_A,
        HOLDER_1,
        "host-2",
        "alice",
        "knows",
        15,
        ReadResult::Answered(0),
    ));

    assert_eq!(audit.for_grant(&GRANT_A).count(), 3);
    assert_eq!(audit.for_grant(&GRANT_B).count(), 1);
    assert_eq!(audit.for_holder(&HOLDER_1).count(), 3);
    assert_eq!(audit.for_holder(&HOLDER_2).count(), 1);

    let exercised = audit.exercised(&GRANT_A);
    assert_eq!(
        exercised,
        vec![
            Exercised {
                host: "host-1".to_owned(),
                subject: term("alice"),
                predicate: term("knows"),
                reads: 2,
                failed: 1,
                positions: BTreeSet::from([10, 12]),
            },
            Exercised {
                host: "host-2".to_owned(),
                subject: term("alice"),
                predicate: term("knows"),
                reads: 1,
                failed: 0,
                positions: BTreeSet::from([15]),
            },
        ]
    );

    let dropped = audit.forget_grant(&GRANT_A);
    assert_eq!(dropped, 3);
    assert_eq!(audit.len(), 1);
    assert_eq!(audit.evicted(), 0);
    assert_eq!(audit.for_grant(&GRANT_A).count(), 0);
    assert_eq!(audit.for_grant(&GRANT_B).count(), 1);
    assert_eq!(audit.forget_grant(&GRANT_A), 0);
}

struct StubSource {
    seq: Cell<u64>,
    fail_on: Term,
}

impl PathSource for StubSource {
    fn objects(&self, subject: &Term, _predicate: &Term) -> Result<Vec<Term>, String> {
        if subject == &self.fail_on {
            Err("store unavailable".to_owned())
        } else {
            Ok(vec![term("obj-1"), term("obj-2")])
        }
    }

    fn journal_seq(&self) -> u64 {
        self.seq.get()
    }
}

#[test]
fn spec_table_audited_source_records_answered_and_failed_lookups() {
    let source = StubSource {
        seq: Cell::new(41),
        fail_on: term("broken"),
    };
    let mut audit = ReadAudit::with_capacity(8);

    {
        let audited = AuditedSource::new(&source, GRANT_A, HOLDER_1, "edge-1", &mut audit);
        assert_eq!(audited.journal_seq(), 41);

        let ok = audited.objects(&term("ok"), &term("rel")).unwrap();
        assert_eq!(ok.len(), 2);

        source.seq.set(42);
        let err = audited.objects(&term("broken"), &term("rel"));
        assert!(err.is_err());
    }

    let entries: Vec<&ReadEntry> = audit.entries().collect();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].host, "edge-1");
    assert_eq!(entries[0].journal_seq, 41);
    assert_eq!(entries[0].result, ReadResult::Answered(2));
    assert_eq!(entries[1].journal_seq, 42);
    assert_eq!(entries[1].result, ReadResult::Failed);
}
