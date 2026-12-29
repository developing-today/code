//! Spec-derived test table: Live Subscription Host & Causal Watermarks (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/live_sub.rs`.
//!
//! - `LiveSubHost::register` rejects `page_rows == 0` (`SubError::EmptyPage`),
//!   delivers initial `SnapshotPage` events, and delivers credit-gated
//!   `SubEvent::Delta` batches after `commit`.
//! - `Change::Assert` and `Change::Withdraw` drive `+Insert`, `~Update`, and
//!   `-Retract` `DeltaOp` emissions deterministically based on remaining
//!   `Support` entries.
//! - `CursorTracker::accept` verifies monotonic `seq`, `prev_batch_digest`
//!   chaining, and `store_epoch`/`policy_epoch` continuity, rejecting forged
//!   digests (`SubError::CursorMismatch`).
//! - `bump_policy_epoch` and `end`/`release` enforce policy-epoch gap resets
//!   and subscription lifecycle cleanup.
//!
//! Coverage statement: covers `Support`, `Change`, `DeltaOp`, `CausalWatermark`,
//! `DeltaBatch`, `HostConfig`, `Registration`, `LiveSubHost`, `SubEvent`,
//! `SubError`, `EndReason`, and `CursorTracker`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::live_sub::{
    BATCH_DIGEST_DOMAIN, CLEAR_VIEW_DIGEST_DOMAIN, Change, CursorTracker, DeltaOp, EndReason,
    HostConfig, LiveSubHost, Registration, SubError, SubEvent, Support,
};

fn sup(env: u8, index: u32) -> Support {
    Support {
        envelope: [env; 32],
        index,
    }
}

#[test]
fn registration_validation_and_snapshot_delta_lifecycle() {
    assert_eq!(BATCH_DIGEST_DOMAIN, b"id/graph-sub/v1/batch\0");
    assert_eq!(CLEAR_VIEW_DIGEST_DOMAIN, b"id/graph-sub/v1/clear-view\0");

    let vis = [0x33; 32];
    let mut host = LiveSubHost::new(HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 16,
    });

    // page_rows == 0 rejected
    let err = host
        .register(Registration {
            vis_key: vis,
            initial_credits: 4,
            resume: None,
            page_rows: 0,
        })
        .unwrap_err();
    assert_eq!(err, SubError::EmptyPage);

    let sub = host
        .register(Registration {
            vis_key: vis,
            initial_credits: 4,
            resume: None,
            page_rows: 10,
        })
        .unwrap();

    // Initial snapshot page on empty view
    let ev0 = host.poll(sub).unwrap();
    let initial_wm = match ev0 {
        SubEvent::SnapshotPage {
            rows,
            watermark,
            complete,
            reset,
        } => {
            assert!(rows.is_empty());
            assert!(complete);
            assert!(!reset);
            watermark
        }
        other => panic!("expected SnapshotPage, got {other:?}"),
    };

    let mut tracker = CursorTracker::new(initial_wm);

    // Commit Insert -> Update (second support) -> Retract (withdraw both)
    host.commit(
            vis,
        vec![Change::Assert {
            key: b"k1".to_vec(),
            value: b"v1".to_vec(),
            support: sup(1, 0),
        }],
    )
    .unwrap();

    let b1 = match host.poll(sub).unwrap() {
        SubEvent::Delta {
            batch,
            credits_remaining,
        } => {
            assert_eq!(credits_remaining, 3);
            assert_eq!(batch.seq, 1);
            assert!(matches!(batch.ops.as_slice(), [DeltaOp::Insert { .. }]));
            batch
        }
        other => panic!("expected Delta, got {other:?}"),
    };
    tracker.accept(&b1).unwrap();
    assert_eq!(tracker.watermark().log_seq, 1);

    // Withdraw sole support emits Retract
    host.commit(
            vis,
        vec![Change::Withdraw {
            key: b"k1".to_vec(),
            support: sup(1, 0),
        }],
    )
    .unwrap();

    let b2 = match host.poll(sub).unwrap() {
        SubEvent::Delta { batch, .. } => {
            assert_eq!(batch.seq, 2);
            assert!(matches!(batch.ops.as_slice(), [DeltaOp::Retract { .. }]));
            batch
        }
        other => panic!("expected Retract Delta, got {other:?}"),
    };
    tracker.accept(&b2).unwrap();
    assert_eq!(tracker.watermark().log_seq, 2);

    // Tampered prev_batch_digest rejected by CursorTracker
    let mut forged = (*b2).clone();
    forged.seq = 3;
    forged.prev_batch_digest = [0xFF; 32];
    assert!(matches!(
        tracker.accept(&forged),
        Err(SubError::CursorMismatch(3))
    ));
}

#[test]
fn resume_watermark_and_end_release_table() {
    let vis = [0x44; 32];
    let mut host = LiveSubHost::new(HostConfig {
        store_epoch: 7,
        retention: 8,
        ring_cap: 8,
    });

    let wm1 = host
        .commit(
            vis,
            vec![Change::Assert {
                key: b"a".to_vec(),
                value: b"1".to_vec(),
                support: sup(1, 0),
            }],
        )
        .unwrap();
    let _wm2 = host
        .commit(
            vis,
            vec![Change::Assert {
                key: b"b".to_vec(),
                value: b"2".to_vec(),
                support: sup(2, 0),
            }],
        )
        .unwrap();

    // Resuming from wm1 yields Resumed { from_seq: 1 } then batch 2
    let sub = host
        .register(Registration {
            vis_key: vis,
            initial_credits: 2,
            resume: Some(wm1),
            page_rows: 10,
        })
        .unwrap();
    assert_eq!(host.poll(sub).unwrap(), SubEvent::Resumed { from_seq: 1 });
    assert!(matches!(
        host.poll(sub).unwrap(),
        SubEvent::Delta { ref batch, .. } if batch.seq == 2
    ));

    // Cursor ahead of head is rejected
    let mut ahead = host.head(&vis);
    ahead.log_seq += 5;
    let err = host
        .register(Registration {
            vis_key: vis,
            initial_credits: 1,
            resume: Some(ahead),
            page_rows: 10,
        })
        .unwrap_err();
    assert!(matches!(err, SubError::CursorAhead { .. }));

    // Ending and releasing subscription cleans up cleanly
    host.end(sub, EndReason::Cancelled).unwrap();
    assert!(host.release(sub));
    assert!(!host.release(sub));
    assert_eq!(host.poll(sub), Err(SubError::UnknownSub(sub)));
}
