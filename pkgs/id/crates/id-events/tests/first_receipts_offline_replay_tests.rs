//! Defensive offline-replay verification tests for
//! `id_events::event_store::first_receipts` (#7612 slice 2, #4405).
//!
//! Covers backward clock-skew replay immunity, causal-order inversion under
//! regressive clocks, waiting-pool hold-time preservation across release,
//! fork-vs-refusal receipt boundaries, `u64::MAX` vs. legacy-cohort ordering,
//! equal-timestamp hash tie-breaking, duplicate deduplication, and durability
//! across store reopens.
//!
//! ABI drift-audit scope (Run 226, 2026-12-31T15:33:27Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `e6ec26c61d3f`.
//! This file is a pure Rust `id-events` offline-replay verification test suite for `first_receipts` with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, FirstReceipts, Ingest};
use id_store::chain::{ChainExt, Event, sign};
use id_store::tag_claims::{SET_KIND, TagOp};
use p2panda_core::{Hash, SigningKey};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn open_store() -> Result<(tempfile::TempDir, EventStore), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    Ok((dir, store))
}

fn tag_ext(op: TagOp) -> ChainExt {
    ChainExt {
        kind: SET_KIND.to_owned(),
        group: None,
        after: Vec::new(),
        tag: Some(op),
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

fn sign_tag_set(
    key: &SigningKey,
    seq: u32,
    backlink: Option<Hash>,
    subject: Hash,
    name: &str,
) -> Result<Event, Box<dyn std::error::Error>> {
    let event = sign(
        key,
        seq,
        backlink,
        None,
        tag_ext(TagOp::Set {
            subject,
            name: name.to_owned(),
            value: None,
        }),
    )?;
    Ok(event)
}

fn test_subject() -> Hash {
    Hash::digest(b"first-receipts-offline-replay-subject")
}

/// Re-ingesting an already-stored event with an earlier (`0`, `1`, `4_999`) or
/// later (`u64::MAX`) clock reading must return `Ingest::Duplicate` and never
/// overwrite its first receipt timestamp.
#[test]
fn backward_clock_skew_reingest_never_moves_first_receipt() -> TestResult {
    let (_dir, mut store) = open_store()?;
    let key = SigningKey::from_bytes(&[0x11; 32]);
    let ev = sign_tag_set(&key, 0, None, test_subject(), "initial")?;

    let first = store.ingest(&ev.bytes, 5_000)?;
    assert!(matches!(first, Ingest::Accepted { .. }));
    assert_eq!(store.first_receipt(&ev.id)?, Some(5_000));

    for skewed_now in [0_u64, 1_u64, 4_999_u64, 5_000_u64, u64::MAX] {
        let replay = store.ingest(&ev.bytes, skewed_now)?;
        assert!(matches!(replay, Ingest::Duplicate { id } if id == ev.id));
        assert_eq!(store.first_receipt(&ev.id)?, Some(5_000));
    }
    Ok(())
}

/// Pins the cross-event clock-regression behavior: because `ingest` records the
/// caller-supplied `now_ms` without monotonic clamping against prior events, a
/// backward clock step between `seq = 0` (`5_000`) and `seq = 1` (`1_000`)
/// causes `FirstReceipts::ordered` to place the causal child ahead of its parent.
#[test]
fn backward_clock_step_between_causal_events_inverts_receipt_order() -> TestResult {
    let (_dir, mut store) = open_store()?;
    let key = SigningKey::from_bytes(&[0x22; 32]);
    let parent = sign_tag_set(&key, 0, None, test_subject(), "parent")?;
    let child = sign_tag_set(&key, 1, Some(parent.id), test_subject(), "child")?;

    assert!(matches!(
        store.ingest(&parent.bytes, 5_000)?,
        Ingest::Accepted { .. }
    ));
    assert!(matches!(
        store.ingest(&child.bytes, 1_000)?,
        Ingest::Accepted { .. }
    ));

    let snapshot = store.first_receipts(&[parent.id, child.id])?;
    assert_eq!(snapshot.get(&parent.id), Some(5_000));
    assert_eq!(snapshot.get(&child.id), Some(1_000));
    assert_eq!(
        snapshot.ordered(&[parent.id, child.id]),
        vec![child.id, parent.id]
    );
    Ok(())
}

/// An out-of-order event held in the waiting pool records its first receipt
/// when first held (`1_000`) and preserves that timestamp when its missing
/// predecessor arrives later (`2_000`) and releases it.
#[test]
fn held_waiting_event_preserves_initial_hold_receipt_after_release() -> TestResult {
    let (_dir, mut store) = open_store()?;
    let key = SigningKey::from_bytes(&[0x33; 32]);
    let first = sign_tag_set(&key, 0, None, test_subject(), "first")?;
    let second = sign_tag_set(&key, 1, Some(first.id), test_subject(), "second")?;

    // Out-of-order arrival: `second` is held at t = 1_000.
    let held = store.ingest(&second.bytes, 1_000)?;
    assert!(matches!(held, Ingest::Waiting { id } if id == second.id));
    assert_eq!(store.first_receipt(&second.id)?, Some(1_000));

    // Predecessor arrives at t = 2_000 and releases `second`.
    let accepted = store.ingest(&first.bytes, 2_000)?;
    assert!(matches!(
        accepted,
        Ingest::Accepted { id, ref released } if id == first.id && released.contains(&second.id)
    ));
    assert_eq!(store.first_receipt(&first.id)?, Some(2_000));
    assert_eq!(store.first_receipt(&second.id)?, Some(1_000));

    let snapshot = store.first_receipts(&[first.id, second.id])?;
    assert_eq!(
        snapshot.ordered(&[first.id, second.id]),
        vec![second.id, first.id]
    );
    Ok(())
}

/// An equivocating fork event records its first receipt in the same transaction
/// as the fork decision, while malformed/refused bytes record no receipt.
#[test]
fn forked_equivocation_records_first_receipt_while_refused_bytes_record_none() -> TestResult {
    let (_dir, mut store) = open_store()?;
    let key = SigningKey::from_bytes(&[0x44; 32]);
    let ev_a = sign_tag_set(&key, 0, None, test_subject(), "branch-a")?;
    let ev_b = sign_tag_set(&key, 0, None, test_subject(), "branch-b")?;

    assert!(matches!(
        store.ingest(&ev_a.bytes, 1_000)?,
        Ingest::Accepted { .. }
    ));
    let fork = store.ingest(&ev_b.bytes, 3_000)?;
    assert!(matches!(fork, Ingest::Fork { seq: 0, .. }));
    assert_eq!(store.first_receipt(&ev_a.id)?, Some(1_000));
    assert_eq!(store.first_receipt(&ev_b.id)?, Some(3_000));

    // Tampered / malformed wire bytes must be refused and leave no receipt.
    let bad_bytes = b"not-a-valid-p2panda-event";
    let refused = store.ingest(bad_bytes, 4_000)?;
    assert!(matches!(refused, Ingest::Refused(_)));
    assert_eq!(store.first_receipt(&Hash::digest(bad_bytes))?, None);
    Ok(())
}

/// Even at `now_ms == u64::MAX`, a timestamped event carries `order_key`
/// `(false, u64::MAX, id)` and sorts strictly before any legacy/unknown ID
/// `(true, 0, legacy_id)`.
#[test]
fn u64_max_receipt_still_sorts_strictly_before_legacy_cohort() -> TestResult {
    let (_dir, mut store) = open_store()?;
    let key = SigningKey::from_bytes(&[0x55; 32]);
    let max_ev = sign_tag_set(&key, 0, None, test_subject(), "max-clock")?;
    assert!(matches!(
        store.ingest(&max_ev.bytes, u64::MAX)?,
        Ingest::Accepted { .. }
    ));

    let legacy_a = Hash::digest(b"legacy-cohort-a");
    let legacy_b = Hash::digest(b"legacy-cohort-b");
    let snapshot = store.first_receipts(&[max_ev.id, legacy_a, legacy_b])?;

    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot.order_key(&max_ev.id), (false, u64::MAX, max_ev.id));
    assert_eq!(snapshot.order_key(&legacy_a), (true, 0, legacy_a));
    assert!(snapshot.order_key(&max_ev.id) < snapshot.order_key(&legacy_a));

    let mut expected_legacy = vec![legacy_a, legacy_b];
    expected_legacy.sort();
    let mut expected = vec![max_ev.id];
    expected.extend(expected_legacy);
    assert_eq!(snapshot.ordered(&[legacy_b, max_ev.id, legacy_a]), expected);
    Ok(())
}

/// When multiple distinct events share an identical receipt timestamp,
/// `FirstReceipts::ordered` breaks ties deterministically by `Hash`, is
/// permutation-invariant, and deduplicates repeated IDs.
#[test]
fn equal_timestamp_ties_break_deterministically_by_hash_and_deduplicate() -> TestResult {
    let (_dir, mut store) = open_store()?;
    let k1 = SigningKey::from_bytes(&[0x61; 32]);
    let k2 = SigningKey::from_bytes(&[0x62; 32]);
    let k3 = SigningKey::from_bytes(&[0x63; 32]);
    let e1 = sign_tag_set(&k1, 0, None, test_subject(), "tie-1")?;
    let e2 = sign_tag_set(&k2, 0, None, test_subject(), "tie-2")?;
    let e3 = sign_tag_set(&k3, 0, None, test_subject(), "tie-3")?;

    for ev in [&e1, &e2, &e3] {
        assert!(matches!(
            store.ingest(&ev.bytes, 4_200)?,
            Ingest::Accepted { .. }
        ));
    }

    let snapshot = store.first_receipts(&[e1.id, e2.id, e3.id])?;
    let mut expected = vec![e1.id, e2.id, e3.id];
    expected.sort();

    assert_eq!(snapshot.ordered(&[e1.id, e2.id, e3.id]), expected);
    assert_eq!(snapshot.ordered(&[e3.id, e2.id, e1.id]), expected);
    assert_eq!(
        snapshot.ordered(&[e2.id, e1.id, e2.id, e3.id, e1.id]),
        expected
    );
    Ok(())
}

/// Empty and duplicate ID queries to `EventStore::first_receipts` are stable
/// and match `FirstReceipts::default()`.
#[test]
fn empty_and_duplicate_snapshot_queries_are_stable() -> TestResult {
    let (_dir, mut store) = open_store()?;
    let empty = store.first_receipts(&[])?;
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty, FirstReceipts::default());
    assert!(empty.ordered(&[]).is_empty());

    let key = SigningKey::from_bytes(&[0x77; 32]);
    let ev = sign_tag_set(&key, 0, None, test_subject(), "dup-query")?;
    assert!(matches!(
        store.ingest(&ev.bytes, 0)?,
        Ingest::Accepted { .. }
    ));

    let deduped = store.first_receipts(&[ev.id, ev.id, ev.id])?;
    assert!(!deduped.is_empty());
    assert_eq!(deduped.len(), 1);
    assert_eq!(deduped.get(&ev.id), Some(0));
    Ok(())
}

/// First receipts for accepted, waiting (held), and forked events all survive
/// store drop and reopen, and post-reopen replays at `now_ms = 0` do not move
/// any stored receipt.
#[test]
fn reopen_persists_accepted_waiting_and_forked_receipts_across_restart() -> TestResult {
    let (dir, mut store) = open_store()?;
    let k_wait = SigningKey::from_bytes(&[0x81; 32]);
    let w0 = sign_tag_set(&k_wait, 0, None, test_subject(), "wait-0")?;
    let w1 = sign_tag_set(&k_wait, 1, Some(w0.id), test_subject(), "wait-1")?;

    let k_fork = SigningKey::from_bytes(&[0x82; 32]);
    let f0_a = sign_tag_set(&k_fork, 0, None, test_subject(), "fork-a")?;
    let f0_b = sign_tag_set(&k_fork, 0, None, test_subject(), "fork-b")?;

    assert!(matches!(
        store.ingest(&w1.bytes, 1_111)?,
        Ingest::Waiting { .. }
    ));
    assert!(matches!(
        store.ingest(&f0_a.bytes, 2_222)?,
        Ingest::Accepted { .. }
    ));
    assert!(matches!(
        store.ingest(&f0_b.bytes, 3_333)?,
        Ingest::Fork { seq: 0, .. }
    ));
    drop(store);

    let mut reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    assert_eq!(reopened.first_receipt(&w1.id)?, Some(1_111));
    assert_eq!(reopened.first_receipt(&f0_a.id)?, Some(2_222));
    assert_eq!(reopened.first_receipt(&f0_b.id)?, Some(3_333));

    // Replaying at clock 0 after restart must not alter any persisted receipt.
    let _ = reopened.ingest(&f0_a.bytes, 0)?;
    let _ = reopened.ingest(&f0_b.bytes, 0)?;
    assert_eq!(reopened.first_receipt(&f0_a.id)?, Some(2_222));
    assert_eq!(reopened.first_receipt(&f0_b.id)?, Some(3_333));
    Ok(())
}
