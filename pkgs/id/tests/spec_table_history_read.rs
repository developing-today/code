#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::history_read`.
//!
//! Covers `RetainedRange::holds`, `HistoryGate::open`, `HistoryGate::page`,
//! `HistoryCursor` accessors, and `HistoryRefusal` precedence (`Unavailable`,
//! `PolicyStale`, `NotRetained`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::history_read::{HistoryGate, HistoryRefusal, RetainedRange};
use id_core::reader_policy::{CollectionId, GrantChange, Operation, ReaderId, ReaderPolicy};

const COLL: CollectionId = [1u8; 32];
const ALICE: ReaderId = [10u8; 32];
const BOB: ReaderId = [11u8; 32];
const RETAINED: RetainedRange = RetainedRange { from: 2, to: 10 };

fn sample_policy() -> ReaderPolicy {
    ReaderPolicy::from_log(&[
        GrantChange::Register(COLL),
        GrantChange::Grant {
            reader: ALICE,
            collection: COLL,
            operation: Operation::ReadEvents,
        },
    ])
}

fn sample_history() -> Vec<(u64, u64)> {
    (1..=12).map(|n| (n, n * 10)).collect()
}

#[test]
fn retained_range_holds_boundary_table() {
    let cases = [
        (0u64, false),
        (1u64, false),
        (2u64, true),
        (6u64, true),
        (10u64, true),
        (11u64, false),
    ];

    for (cut, expected) in cases {
        assert_eq!(RETAINED.holds(cut), expected, "cut={cut}");
    }
}

#[test]
fn history_gate_open_refusal_matrix() {
    let policy = sample_policy();

    // Unauthorized reader always receives Unavailable regardless of cut or staleness.
    let stale_gate = HistoryGate::new(&policy, COLL, RETAINED, 5_000, 1_000);
    assert_eq!(stale_gate.open(&BOB, 5), Err(HistoryRefusal::Unavailable));
    assert_eq!(stale_gate.open(&BOB, 99), Err(HistoryRefusal::Unavailable));

    // Authorized reader with stale policy gets PolicyStale.
    assert_eq!(
        stale_gate.open(&ALICE, 5),
        Err(HistoryRefusal::PolicyStale { requested_cut: 5 })
    );

    // Authorized reader with fresh policy but out-of-range cut gets NotRetained.
    let fresh_gate = HistoryGate::new(&policy, COLL, RETAINED, 1_000, 1_000);
    assert_eq!(
        fresh_gate.open(&ALICE, 1),
        Err(HistoryRefusal::NotRetained {
            requested_cut: 1,
            retained: RETAINED,
        })
    );
    assert_eq!(
        fresh_gate.open(&ALICE, 11),
        Err(HistoryRefusal::NotRetained {
            requested_cut: 11,
            retained: RETAINED,
        })
    );

    // Valid open returns a cursor anchored to the requested cut.
    let cursor = fresh_gate.open(&ALICE, 7).expect("valid open");
    assert_eq!(cursor.cut(), 7);
    assert_eq!(cursor.after(), None);
}

#[test]
fn history_gate_paging_caps_at_cut_and_tracks_after_cursor() {
    let policy = sample_policy();
    let gate = HistoryGate::new(&policy, COLL, RETAINED, 0, 1_000);
    let history = sample_history();

    let cursor = gate.open(&ALICE, 6).expect("open cut 6");
    let page1 = gate.page(&ALICE, &cursor, &history, 3).expect("page 1");
    assert_eq!(page1.items, vec![10, 20, 30]);
    let next1 = page1.next.expect("more items up to cut 6");
    assert_eq!(next1.cut(), 6);
    assert_eq!(next1.after(), Some(3));

    let page2 = gate.page(&ALICE, &next1, &history, 3).expect("page 2");
    assert_eq!(page2.items, vec![40, 50, 60]);
    assert!(page2.next.is_none());

    // Another reader cannot resume Alice's cursor.
    assert_eq!(
        gate.page(&BOB, &cursor, &history, 3),
        Err(HistoryRefusal::Unavailable)
    );
}
