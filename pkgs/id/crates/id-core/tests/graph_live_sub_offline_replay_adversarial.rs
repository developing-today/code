//! Offline-replay adversarial tests for `id_core::graph::live_sub` (#21460).
//!
//! Covers fail-closed cursor digest/ahead validation, `CursorTracker` duplicate,
//! skip, fork, and epoch-mismatch rejection, `VisKey` cross-scope isolation,
//! `clear_view` monotonic revocation boundaries, retention/epoch reset snapshots,
//! credit backpressure and ring-overflow gap recovery, attributed-support
//! idempotency, and `deny_unknown_fields` wire deserialization hardening.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::live_sub::{
    CausalWatermark, Change, CursorTracker, DeltaBatch, DeltaOp, GapReason, HostConfig,
    LiveSubHost, Registration, Row, SubError, SubEvent, Support, VisKey,
};

const KEY_A: VisKey = [0xA1; 32];
const KEY_B: VisKey = [0xB2; 32];

const fn host_cfg(retention: usize, ring_cap: usize) -> HostConfig {
    HostConfig {
        store_epoch: 7,
        retention,
        ring_cap,
    }
}

fn sup(id: u8) -> Support {
    Support {
        envelope: [id; 32],
        index: u32::from(id),
    }
}

fn assert_row(key: &str, value: &str, id: u8) -> Change {
    Change::Assert {
        key: key.as_bytes().to_vec(),
        value: value.as_bytes().to_vec(),
        support: sup(id),
    }
}

fn withdraw_row(key: &str, id: u8) -> Change {
    Change::Withdraw {
        key: key.as_bytes().to_vec(),
        support: sup(id),
    }
}

fn reg(vis_key: VisKey, credits: u64, resume: Option<CausalWatermark>) -> Registration {
    Registration {
        vis_key,
        initial_credits: credits,
        resume,
        page_rows: 16,
    }
}

#[test]
fn forged_cursor_digest_and_cursor_ahead_fail_closed_without_creating_subscription() {
    let mut host = LiveSubHost::new(host_cfg(8, 4));
    let _w1 = host
        .commit(KEY_A, vec![assert_row("k1", "v1", 1)])
        .unwrap()
        .unwrap();
    let w2 = host
        .commit(KEY_A, vec![assert_row("k2", "v2", 2)])
        .unwrap()
        .unwrap();
    let _w3 = host
        .commit(KEY_A, vec![assert_row("k3", "v3", 3)])
        .unwrap()
        .unwrap();

    let mut forged = w2;
    forged.prev_delta_digest[0] ^= 0x01;
    assert_eq!(
        host.register(reg(KEY_A, 4, Some(forged))).unwrap_err(),
        SubError::CursorMismatch(2)
    );

    let forged_genesis = CausalWatermark {
        store_epoch: 7,
        log_seq: 0,
        prev_delta_digest: [0x01; 32],
        policy_epoch: 0,
    };
    assert_eq!(
        host.register(reg(KEY_A, 4, Some(forged_genesis)))
            .unwrap_err(),
        SubError::CursorMismatch(0)
    );

    let ahead = CausalWatermark {
        store_epoch: 7,
        log_seq: 4,
        prev_delta_digest: [0xFF; 32],
        policy_epoch: 0,
    };
    assert_eq!(
        host.register(reg(KEY_A, 4, Some(ahead))).unwrap_err(),
        SubError::CursorAhead { cursor: 4, head: 3 }
    );

    let empty_page = Registration {
        vis_key: KEY_A,
        initial_credits: 1,
        resume: None,
        page_rows: 0,
    };
    assert_eq!(host.register(empty_page).unwrap_err(), SubError::EmptyPage);
}

#[test]
fn cursor_tracker_rejects_replay_duplicate_skip_fork_and_epoch_mismatch() {
    let mut host = LiveSubHost::new(host_cfg(8, 4));
    let genesis = host.head(&KEY_A);
    let sub = host.register(reg(KEY_A, 8, None)).unwrap();
    let snap = host.poll(sub).unwrap();
    assert!(matches!(
        snap,
        SubEvent::SnapshotPage {
            complete: true,
            reset: false,
            ..
        }
    ));

    let _w1 = host
        .commit(KEY_A, vec![assert_row("k1", "v1", 1)])
        .unwrap()
        .unwrap();
    let _w2 = host
        .commit(KEY_A, vec![assert_row("k2", "v2", 2)])
        .unwrap()
        .unwrap();

    let batch1 = match host.poll(sub).unwrap() {
        SubEvent::Delta { batch, .. } => batch,
        other => panic!("expected batch 1 delta, got {other:?}"),
    };
    let batch2 = match host.poll(sub).unwrap() {
        SubEvent::Delta { batch, .. } => batch,
        other => panic!("expected batch 2 delta, got {other:?}"),
    };

    let mut tracker = CursorTracker::new(genesis);
    tracker.accept(&batch1).unwrap();
    let after_b1 = tracker.watermark();

    // Replaying batch 1 again must fail closed without mutating tracker state.
    assert_eq!(
        tracker.accept(&batch1).unwrap_err(),
        SubError::CursorMismatch(1)
    );
    assert_eq!(tracker.watermark(), after_b1);

    // Skipping ahead to seq 3 must fail closed.
    let mut skipped = (*batch2).clone();
    skipped.seq = 3;
    assert_eq!(
        tracker.accept(&skipped).unwrap_err(),
        SubError::CursorMismatch(3)
    );

    // Forked predecessor digest must fail closed.
    let mut forked = (*batch2).clone();
    forked.prev_batch_digest[31] ^= 0x80;
    assert_eq!(
        tracker.accept(&forked).unwrap_err(),
        SubError::CursorMismatch(2)
    );

    // Store epoch and policy epoch mismatches must fail closed.
    let mut wrong_store = (*batch2).clone();
    wrong_store.store_epoch += 1;
    assert_eq!(
        tracker.accept(&wrong_store).unwrap_err(),
        SubError::CursorMismatch(2)
    );

    let mut wrong_policy = (*batch2).clone();
    wrong_policy.policy_epoch += 1;
    assert_eq!(
        tracker.accept(&wrong_policy).unwrap_err(),
        SubError::CursorMismatch(2)
    );

    // Genuine batch 2 advances tracker cleanly.
    tracker.accept(&batch2).unwrap();
    assert_eq!(tracker.watermark(), batch2.watermark_after().unwrap());
}

#[test]
fn cross_vis_key_isolation_prevents_delta_and_cursor_leakage() {
    let mut host = LiveSubHost::new(host_cfg(8, 4));
    let sub_a = host.register(reg(KEY_A, 4, None)).unwrap();
    let sub_b = host.register(reg(KEY_B, 4, None)).unwrap();
    let _ = host.poll(sub_a).unwrap();
    let _ = host.poll(sub_b).unwrap();

    let head_a = host
        .commit(KEY_A, vec![assert_row("secret", "a-only", 1)])
        .unwrap()
        .unwrap();
    assert!(matches!(host.poll(sub_a).unwrap(), SubEvent::Delta { .. }));
    assert!(matches!(
        host.poll(sub_b).unwrap(),
        SubEvent::Heartbeat { watermark } if watermark.log_seq == 0
    ));

    // Using KEY_A's watermark on untouched KEY_B fails with CursorAhead.
    assert_eq!(
        host.register(reg(KEY_B, 4, Some(head_a))).unwrap_err(),
        SubError::CursorAhead { cursor: 1, head: 0 }
    );

    // Once KEY_B also reaches seq 1, KEY_A's digest still fails with CursorMismatch.
    let _head_b = host
        .commit(KEY_B, vec![assert_row("other", "b-only", 2)])
        .unwrap()
        .unwrap();
    assert_eq!(
        host.register(reg(KEY_B, 4, Some(head_a))).unwrap_err(),
        SubError::CursorMismatch(1)
    );
}

#[test]
fn clear_view_advances_monotonic_watermark_and_invalidates_pre_revocation_cursors() {
    let mut host = LiveSubHost::new(host_cfg(8, 4));
    let sub = host.register(reg(KEY_A, 4, None)).unwrap();
    let _ = host.poll(sub).unwrap();

    let _w1 = host
        .commit(KEY_A, vec![assert_row("k1", "v1", 1)])
        .unwrap()
        .unwrap();
    let pre_clear = host
        .commit(KEY_A, vec![assert_row("k2", "v2", 2)])
        .unwrap()
        .unwrap();

    host.clear_view(&KEY_A);
    assert_eq!(
        host.poll(sub).unwrap(),
        SubEvent::GapReset {
            reason: GapReason::PolicyEpoch
        }
    );

    let post_clear = host.head(&KEY_A);
    assert!(post_clear.log_seq > pre_clear.log_seq);
    assert!(post_clear.policy_epoch > pre_clear.policy_epoch);
    assert_ne!(post_clear.prev_delta_digest, pre_clear.prev_delta_digest);

    // Pre-revocation cursor cannot silently resume: forces an empty reset snapshot.
    let resumed = host.register(reg(KEY_A, 4, Some(pre_clear))).unwrap();
    match host.poll(resumed).unwrap() {
        SubEvent::SnapshotPage {
            rows,
            watermark,
            complete,
            reset,
        } => {
            assert!(rows.is_empty());
            assert_eq!(watermark, post_clear);
            assert!(complete);
            assert!(reset);
        }
        other => panic!("expected empty reset snapshot after clear_view, got {other:?}"),
    }

    // Forged cursor claiming post_clear seq + policy_epoch with stale digest fails closed.
    let forged_post = CausalWatermark {
        store_epoch: post_clear.store_epoch,
        log_seq: post_clear.log_seq,
        prev_delta_digest: pre_clear.prev_delta_digest,
        policy_epoch: post_clear.policy_epoch,
    };
    assert_eq!(
        host.register(reg(KEY_A, 4, Some(forged_post))).unwrap_err(),
        SubError::CursorMismatch(post_clear.log_seq)
    );
}

#[test]
fn epoch_change_and_retention_eviction_force_reset_snapshot_never_silent_drop() {
    let mut host = LiveSubHost::new(host_cfg(2, 4));
    let w1 = host
        .commit(KEY_A, vec![assert_row("k1", "v1", 1)])
        .unwrap()
        .unwrap();
    let _w2 = host
        .commit(KEY_A, vec![assert_row("k2", "v2", 2)])
        .unwrap()
        .unwrap();
    let w3 = host
        .commit(KEY_A, vec![assert_row("k3", "v3", 3)])
        .unwrap()
        .unwrap();
    let _w4 = host
        .commit(KEY_A, vec![assert_row("k4", "v4", 4)])
        .unwrap()
        .unwrap();

    // Retained cursor w3 resumes cleanly with batch 4.
    let sub_retained = host.register(reg(KEY_A, 4, Some(w3))).unwrap();
    assert_eq!(
        host.poll(sub_retained).unwrap(),
        SubEvent::Resumed { from_seq: 3 }
    );
    match host.poll(sub_retained).unwrap() {
        SubEvent::Delta { batch, .. } => assert_eq!(batch.seq, 4),
        other => panic!("expected batch 4 delta on retained resume, got {other:?}"),
    }

    // Evicted cursor w1 cannot be verified from history -> forces reset snapshot.
    let sub_evicted = host.register(reg(KEY_A, 4, Some(w1))).unwrap();
    match host.poll(sub_evicted).unwrap() {
        SubEvent::SnapshotPage {
            rows,
            complete,
            reset,
            ..
        } => {
            assert_eq!(rows.len(), 4);
            assert!(complete);
            assert!(reset);
        }
        other => panic!("expected reset snapshot for evicted cursor, got {other:?}"),
    }

    // Wrong store_epoch forces reset snapshot.
    let mut stale_store = w3;
    stale_store.store_epoch = 99;
    let sub_store = host.register(reg(KEY_A, 4, Some(stale_store))).unwrap();
    assert!(matches!(
        host.poll(sub_store).unwrap(),
        SubEvent::SnapshotPage {
            reset: true,
            complete: true,
            ..
        }
    ));

    // Wrong policy_epoch forces reset snapshot.
    let mut stale_policy = w3;
    stale_policy.policy_epoch = 99;
    let sub_policy = host.register(reg(KEY_A, 4, Some(stale_policy))).unwrap();
    assert!(matches!(
        host.poll(sub_policy).unwrap(),
        SubEvent::SnapshotPage {
            reset: true,
            complete: true,
            ..
        }
    ));
}

#[test]
fn credit_backpressure_stalls_and_ring_overflow_emits_gap_reset_recoverable_by_resnapshot() {
    let mut host = LiveSubHost::new(host_cfg(8, 2));
    let sub = host.register(reg(KEY_A, 1, None)).unwrap();
    let _ = host.poll(sub).unwrap();

    let _ = host
        .commit(KEY_A, vec![assert_row("k1", "v1", 1)])
        .unwrap()
        .unwrap();
    let _ = host
        .commit(KEY_A, vec![assert_row("k2", "v2", 2)])
        .unwrap()
        .unwrap();

    match host.poll(sub).unwrap() {
        SubEvent::Delta {
            batch,
            credits_remaining,
        } => {
            assert_eq!(batch.seq, 1);
            assert_eq!(credits_remaining, 0);
        }
        other => panic!("expected first delta with 0 credits remaining, got {other:?}"),
    }
    assert_eq!(host.poll(sub).unwrap(), SubEvent::Stalled { pending: 1 });

    // Two more commits overflow ring_cap=2 (1 already pending + 2 new).
    let _ = host
        .commit(KEY_A, vec![assert_row("k3", "v3", 3)])
        .unwrap()
        .unwrap();
    let _ = host
        .commit(KEY_A, vec![assert_row("k4", "v4", 4)])
        .unwrap()
        .unwrap();
    assert_eq!(
        host.poll(sub).unwrap(),
        SubEvent::GapReset {
            reason: GapReason::Overflow
        }
    );

    host.resnapshot(sub).unwrap();
    match host.poll(sub).unwrap() {
        SubEvent::SnapshotPage {
            rows,
            complete,
            reset,
            ..
        } => {
            assert_eq!(rows.len(), 4);
            assert!(complete);
            assert!(reset);
        }
        other => panic!("expected recovery snapshot after resnapshot, got {other:?}"),
    }
}

#[test]
fn attributed_support_idempotency_and_partial_vs_final_withdrawal() {
    let mut host = LiveSubHost::new(host_cfg(8, 8));
    let sub = host.register(reg(KEY_A, 8, None)).unwrap();
    let _ = host.poll(sub).unwrap();

    let w1 = host
        .commit(KEY_A, vec![assert_row("k", "v1", 1)])
        .unwrap()
        .unwrap();
    // Replaying identical assertion is a no-op and does not advance log_seq.
    assert!(
        host.commit(KEY_A, vec![assert_row("k", "v1", 1)])
            .unwrap()
            .is_none()
    );
    assert_eq!(host.head(&KEY_A), w1);

    let _w2 = host
        .commit(KEY_A, vec![assert_row("k", "v1", 2)])
        .unwrap()
        .unwrap();
    let _w3 = host
        .commit(KEY_A, vec![withdraw_row("k", 1)])
        .unwrap()
        .unwrap();
    // Replaying the same withdrawal is a no-op.
    assert!(
        host.commit(KEY_A, vec![withdraw_row("k", 1)])
            .unwrap()
            .is_none()
    );
    let _w4 = host
        .commit(KEY_A, vec![withdraw_row("k", 2)])
        .unwrap()
        .unwrap();

    let d1 = match host.poll(sub).unwrap() {
        SubEvent::Delta { batch, .. } => batch,
        other => panic!("expected insert delta, got {other:?}"),
    };
    assert!(matches!(d1.ops.as_slice(), [DeltaOp::Insert { .. }]));

    let d2 = match host.poll(sub).unwrap() {
        SubEvent::Delta { batch, .. } => batch,
        other => panic!("expected second-support update, got {other:?}"),
    };
    assert!(matches!(
        d2.ops.as_slice(),
        [DeltaOp::Update { support, .. }] if support.len() == 2
    ));

    let d3 = match host.poll(sub).unwrap() {
        SubEvent::Delta { batch, .. } => batch,
        other => panic!("expected partial-withdraw update, got {other:?}"),
    };
    assert!(matches!(
        d3.ops.as_slice(),
        [DeltaOp::Update { support, .. }] if support == &[sup(2)]
    ));

    let d4 = match host.poll(sub).unwrap() {
        SubEvent::Delta { batch, .. } => batch,
        other => panic!("expected final retract delta, got {other:?}"),
    };
    assert!(matches!(
        d4.ops.as_slice(),
        [DeltaOp::Retract { removed, .. }] if removed == &[sup(2)]
    ));
}

#[test]
fn wire_serde_rejects_unknown_fields_on_watermark_batch_row_and_support() {
    let bad_watermark = r#"{"store_epoch":1,"log_seq":0,"prev_delta_digest":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"policy_epoch":0,"extra":1}"#;
    assert!(serde_json::from_str::<CausalWatermark>(bad_watermark).is_err());

    let bad_batch = r#"{"seq":1,"prev_batch_digest":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"store_epoch":1,"policy_epoch":0,"ops":[],"smuggled":true}"#;
    assert!(serde_json::from_str::<DeltaBatch>(bad_batch).is_err());

    let bad_row = r#"{"key":[1],"value":[2],"support":[],"extra":"nope"}"#;
    assert!(serde_json::from_str::<Row>(bad_row).is_err());

    let bad_support = r#"{"envelope":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"index":0,"extra":1}"#;
    assert!(serde_json::from_str::<Support>(bad_support).is_err());
}
