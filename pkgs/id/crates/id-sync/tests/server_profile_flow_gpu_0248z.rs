//! Integration tests for `id_sync::server_profile` covering `FlowController`
//! credit-window conservation, pause/resume backpressure, and `GpuWorkCommit`
//! Ed25519 signature verification + `GpuCommitLedger` monotonic sequencing.
//!
//! Refs #27689.

use ed25519_dalek::SigningKey;
use id_sync::server_profile::{
    BackpressureCredit, FlowController, GpuCommitLedger, ServerProfileError, sign_gpu_commit,
    verify_gpu_commit,
};

#[test]
fn flow_controller_conserves_credits_and_enforces_pause_and_window_cap()
-> Result<(), Box<dyn std::error::Error>> {
    // Reject zero max window or initial credit exceeding max window.
    assert!(matches!(
        FlowController::new(7, 0, 0),
        Err(ServerProfileError::InvalidBackpressure(_))
    ));
    assert!(matches!(
        FlowController::new(7, 2_048, 1_024),
        Err(ServerProfileError::InvalidBackpressure(_))
    ));

    let mut fc = FlowController::new(7, 512, 1_024)?;
    assert_eq!(fc.available_credit(), 512);
    assert_eq!(fc.total_granted(), 512);
    assert_eq!(fc.total_consumed(), 0);
    assert!(!fc.is_paused());

    // Consume 300 bytes; conservation invariant: total_granted == total_consumed + available_credit.
    fc.try_consume(300)?;
    assert_eq!(fc.available_credit(), 212);
    assert_eq!(fc.total_consumed(), 300);
    assert_eq!(
        fc.total_granted(),
        fc.total_consumed() + fc.available_credit()
    );

    // Over-consuming fails with WindowExhausted and leaves state unchanged.
    assert_eq!(
        fc.try_consume(213),
        Err(ServerProfileError::WindowExhausted {
            stream_id: 7,
            needed: 213,
            available: 212,
        })
    );
    assert_eq!(fc.available_credit(), 212);

    // Mismatched stream_id or over-window replenishment is rejected without mutating state.
    assert!(matches!(
        fc.apply_credit(&BackpressureCredit {
            stream_id: 99,
            grant_bytes: 100,
            pause: false,
        }),
        Err(ServerProfileError::InvalidBackpressure(_))
    ));
    assert!(matches!(
        fc.apply_credit(&BackpressureCredit {
            stream_id: 7,
            grant_bytes: 900,
            pause: false,
        }),
        Err(ServerProfileError::InvalidBackpressure(_))
    ));

    // Pause blocks consumption even when credit is available.
    fc.apply_credit(&BackpressureCredit {
        stream_id: 7,
        grant_bytes: 200,
        pause: true,
    })?;
    assert!(fc.is_paused());
    assert_eq!(fc.available_credit(), 412);
    assert_eq!(
        fc.try_consume(1),
        Err(ServerProfileError::Paused { stream_id: 7 })
    );

    // Unpause resumes consumption and preserves conservation invariant.
    fc.apply_credit(&BackpressureCredit {
        stream_id: 7,
        grant_bytes: 0,
        pause: false,
    })?;
    assert!(!fc.is_paused());
    fc.try_consume(412)?;
    assert_eq!(fc.available_credit(), 0);
    assert_eq!(fc.total_granted(), 712);
    assert_eq!(fc.total_consumed(), 712);
    Ok(())
}

#[test]
fn gpu_work_commit_verification_tamper_detection_and_monotonic_ledger()
-> Result<(), Box<dyn std::error::Error>> {
    let worker_a = SigningKey::from_bytes(&[31_u8; 32]);
    let worker_b = SigningKey::from_bytes(&[47_u8; 32]);

    let commit1 = sign_gpu_commit(
        &worker_a,
        100,
        [1_u8; 32],
        [2_u8; 32],
        10,
        1,
        1_700_000_001_000,
    )?;
    verify_gpu_commit(&commit1)?;

    // Tampering with any signed field must fail strict Ed25519 verification.
    let mut tampered_output = commit1.clone();
    tampered_output.output_digest[0] ^= 0x01;
    assert!(matches!(
        verify_gpu_commit(&tampered_output),
        Err(ServerProfileError::GpuCommit(_))
    ));

    let mut tampered_epoch = commit1.clone();
    tampered_epoch.base_epoch += 1;
    assert!(matches!(
        verify_gpu_commit(&tampered_epoch),
        Err(ServerProfileError::GpuCommit(_))
    ));

    let mut ledger = GpuCommitLedger::new();
    ledger.admit(&commit1)?;

    // Replaying the same or lower result_seq for the same (worker, base_epoch) is refused.
    assert!(matches!(
        ledger.admit(&commit1),
        Err(ServerProfileError::GpuCommit(_))
    ));
    let regressed = sign_gpu_commit(
        &worker_a,
        101,
        [1_u8; 32],
        [3_u8; 32],
        10,
        0,
        1_700_000_002_000,
    )?;
    assert!(matches!(
        ledger.admit(&regressed),
        Err(ServerProfileError::GpuCommit(_))
    ));

    // Advancing result_seq on the same epoch succeeds.
    let commit2 = sign_gpu_commit(
        &worker_a,
        102,
        [1_u8; 32],
        [4_u8; 32],
        10,
        2,
        1_700_000_003_000,
    )?;
    ledger.admit(&commit2)?;

    // Different epoch for same worker and same epoch for different worker have independent sequences.
    let new_epoch = sign_gpu_commit(
        &worker_a,
        103,
        [1_u8; 32],
        [5_u8; 32],
        11,
        1,
        1_700_000_004_000,
    )?;
    let other_worker = sign_gpu_commit(
        &worker_b,
        104,
        [1_u8; 32],
        [6_u8; 32],
        10,
        1,
        1_700_000_005_000,
    )?;
    ledger.admit(&new_epoch)?;
    ledger.admit(&other_worker)?;
    Ok(())
}
