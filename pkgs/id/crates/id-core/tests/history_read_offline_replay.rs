//! Defensive offline-replay verification tests for `id_core::history_read`.
//!
//! Threat model (Refs #22966):
//! - Replaying historical content cuts after reader removal must fail closed
//!   with `HistoryRefusal::Unavailable`.
//! - Replaying previously issued `HistoryCursor` values across revocations,
//!   other readers, or other collections must fail with
//!   `HistoryRefusal::Unavailable`. (A revoke-then-regrant cycle is decided
//!   against the current policy: the cursor is refused while revoked and
//!   resumes once the grant is back, per `ReaderPolicy::resume`.)
//! - Stale policy views and retained-range compaction must block both `open`
//!   and `page` for authorized readers without creating existence or range
//!   oracles for unauthorized readers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::history_read::{HistoryGate, HistoryRefusal, RetainedRange};
use id_core::reader_policy::{CollectionId, GrantChange, Operation, ReaderId, ReaderPolicy};

const COLLECTION_A: CollectionId = [0x11; 32];
const COLLECTION_B: CollectionId = [0x22; 32];
const UNKNOWN_COLLECTION: CollectionId = [0x99; 32];
const ALICE: ReaderId = [0xA1; 32];
const BOB: ReaderId = [0xB2; 32];
const RETAINED: RetainedRange = RetainedRange { from: 1, to: 10 };

fn grant_read(reader: ReaderId, collection: CollectionId) -> GrantChange {
    GrantChange::Grant {
        reader,
        collection,
        operation: Operation::ReadEvents,
    }
}

fn revoke_read(reader: ReaderId, collection: CollectionId) -> GrantChange {
    GrantChange::Revoke {
        reader,
        collection,
        operation: Operation::ReadEvents,
    }
}

fn sample_history() -> Vec<(u64, u64)> {
    (1..=10).map(|pos| (pos, pos * 10)).collect()
}

#[test]
fn replaying_historical_cut_after_revocation_returns_unavailable() {
    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
    ]);
    let before = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
    assert!(before.open(&ALICE, 3).is_ok());

    policy.apply(&revoke_read(ALICE, COLLECTION_A));
    let after = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);

    assert_eq!(after.open(&ALICE, 1), Err(HistoryRefusal::Unavailable));
    assert_eq!(after.open(&ALICE, 3), Err(HistoryRefusal::Unavailable));
    assert_eq!(after.open(&ALICE, 99), Err(HistoryRefusal::Unavailable));
}

#[test]
fn replaying_saved_cursor_after_revocation_refuses_next_page_without_oracle() {
    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
    ]);
    let history = sample_history();
    let saved_cursor = {
        let gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
        let cursor = gate.open(&ALICE, 10).unwrap();
        let page1 = gate.page(&ALICE, &cursor, &history, 3).unwrap();
        assert_eq!(page1.items, vec![10, 20, 30]);
        page1.next.unwrap()
    };

    policy.apply(&revoke_read(ALICE, COLLECTION_A));

    // Even when policy is stale AND retained range no longer holds the cut,
    // an unauthorized reader must receive only `Unavailable`.
    let compacted = RetainedRange { from: 20, to: 30 };
    let stale_gate = HistoryGate::new(&policy, COLLECTION_A, compacted, 5_000, 1_000);
    assert_eq!(
        stale_gate.page(&ALICE, &saved_cursor, &history, 3),
        Err(HistoryRefusal::Unavailable)
    );
}

#[test]
fn replaying_cursor_across_collections_returns_unavailable() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        GrantChange::Register(COLLECTION_B),
        grant_read(ALICE, COLLECTION_A),
        grant_read(ALICE, COLLECTION_B),
    ]);
    let history = sample_history();
    let gate_a = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
    let gate_b = HistoryGate::new(&policy, COLLECTION_B, RETAINED, 0, 1_000);

    let cursor_a = gate_a.open(&ALICE, 8).unwrap();
    assert_eq!(
        gate_b.page(&ALICE, &cursor_a, &history, 4),
        Err(HistoryRefusal::Unavailable)
    );
}

#[test]
fn replaying_cursor_as_another_authorized_reader_returns_unavailable() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
        grant_read(BOB, COLLECTION_A),
    ]);
    let history = sample_history();
    let gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);

    let alice_cursor = gate.open(&ALICE, 6).unwrap();
    assert_eq!(
        gate.page(&BOB, &alice_cursor, &history, 2),
        Err(HistoryRefusal::Unavailable)
    );
}

#[test]
fn stale_policy_view_blocks_open_and_cursor_resume_at_exact_boundary() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
    ]);
    let history = sample_history();

    let at_boundary = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 1_000, 1_000);
    let cursor = at_boundary.open(&ALICE, 7).unwrap();
    let page1 = at_boundary.page(&ALICE, &cursor, &history, 2).unwrap();
    let next = page1.next.unwrap();

    let past_boundary = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 1_001, 1_000);
    assert_eq!(
        past_boundary.open(&ALICE, 7),
        Err(HistoryRefusal::PolicyStale { requested_cut: 7 })
    );
    assert_eq!(
        past_boundary.page(&ALICE, &next, &history, 2),
        Err(HistoryRefusal::PolicyStale { requested_cut: 7 })
    );
    // Unauthorized reader on stale gate still sees only Unavailable.
    assert_eq!(
        past_boundary.open(&BOB, 7),
        Err(HistoryRefusal::Unavailable)
    );
    let unknown_gate = HistoryGate::new(&policy, UNKNOWN_COLLECTION, RETAINED, 1_001, 1_000);
    assert_eq!(
        unknown_gate.open(&ALICE, 7),
        Err(HistoryRefusal::Unavailable)
    );
}

#[test]
fn retained_range_compaction_mid_pagination_refuses_active_cursor() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
    ]);
    let history = sample_history();
    let full_gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
    let cursor = full_gate.open(&ALICE, 5).unwrap();
    let page1 = full_gate.page(&ALICE, &cursor, &history, 2).unwrap();
    let next = page1.next.unwrap();

    let compacted = RetainedRange { from: 6, to: 10 };
    let compacted_gate = HistoryGate::new(&policy, COLLECTION_A, compacted, 0, 1_000);
    assert_eq!(
        compacted_gate.page(&ALICE, &next, &history, 2),
        Err(HistoryRefusal::NotRetained {
            requested_cut: 5,
            retained: compacted,
        })
    );
    // Unauthorized reader gets no retained-range disclosure.
    assert_eq!(
        compacted_gate.open(&BOB, 5),
        Err(HistoryRefusal::Unavailable)
    );
}

#[test]
fn cursor_pagination_clamps_zero_limit_and_never_crosses_cut() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
    ]);
    let history = sample_history();
    let gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);

    let cursor = gate.open(&ALICE, 3).unwrap();
    assert_eq!(cursor.cut(), 3);
    assert_eq!(cursor.after(), None);

    // limit = 0 clamps to 1 item per page.
    let p1 = gate.page(&ALICE, &cursor, &history, 0).unwrap();
    assert_eq!(p1.items, vec![10]);
    let c1 = p1.next.unwrap();
    assert_eq!(c1.after(), Some(1));

    let p2 = gate.page(&ALICE, &c1, &history, 0).unwrap();
    assert_eq!(p2.items, vec![20]);
    let c2 = p2.next.unwrap();
    assert_eq!(c2.after(), Some(2));

    let p3 = gate.page(&ALICE, &c2, &history, 0).unwrap();
    assert_eq!(p3.items, vec![30]);
    assert!(p3.next.is_none());

    // Replaying c2 deterministically returns the same bounded tail and never passes cut 3.
    let p3_replay = gate.page(&ALICE, &c2, &history, 100).unwrap();
    assert_eq!(p3_replay.items, vec![30]);
    assert!(p3_replay.next.is_none());
}

#[test]
fn revoke_and_regrant_advances_revision_and_resume_redecides_against_current_policy() {
    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
    ]);
    let history = sample_history();
    let old_cursor = {
        let gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
        gate.open(&ALICE, 8).unwrap()
    };
    let old_rev = old_cursor.policy_revision();

    policy.apply(&revoke_read(ALICE, COLLECTION_A));

    // While the revocation is in force, replaying the prior cursor is rejected:
    // `ReaderPolicy::resume` re-decides against the current policy.
    let revoked_gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
    assert_eq!(
        revoked_gate.page(&ALICE, &old_cursor, &history, 4),
        Err(HistoryRefusal::Unavailable)
    );

    policy.apply(&grant_read(ALICE, COLLECTION_A));

    let gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
    let fresh_cursor = gate.open(&ALICE, 8).unwrap();
    assert!(fresh_cursor.policy_revision() > old_rev);

    // Current main contract: `resume` does not pin the issuing revision — it
    // returns a fresh authorization at the current revision when a fresh
    // decision still allows the same read (see `reader_policy::resume` and
    // its `preview_then_revocation_needs_a_fresh_decision` test). A re-grant
    // therefore restores the prior cursor, serving the bounded cut.
    let page = gate.page(&ALICE, &old_cursor, &history, 4).unwrap();
    assert_eq!(page.items, vec![10, 20, 30, 40]);
}


// ---- fix-forward r11 content-compare union (published/offline-replay-history-read-20261225-121925z-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn revoke_and_regrant_advances_revision_and_invalidates_prior_cursor() {
    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COLLECTION_A),
        grant_read(ALICE, COLLECTION_A),
    ]);
    let history = sample_history();
    let old_cursor = {
        let gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
        gate.open(&ALICE, 8).unwrap()
    };
    let old_rev = old_cursor.policy_revision();

    policy.apply(&revoke_read(ALICE, COLLECTION_A));
    policy.apply(&grant_read(ALICE, COLLECTION_A));

    let gate = HistoryGate::new(&policy, COLLECTION_A, RETAINED, 0, 1_000);
    let fresh_cursor = gate.open(&ALICE, 8).unwrap();
    assert!(fresh_cursor.policy_revision() > old_rev);

    // Replaying the pre-revocation cursor must still be rejected.
    assert_eq!(
        gate.page(&ALICE, &old_cursor, &history, 4),
        Err(HistoryRefusal::Unavailable)
    );
}
