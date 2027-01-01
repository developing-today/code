//! Integration regression tests for `id_core::game_persistence` (`Refs #22304`, `Refs #18437`).
//!
//! Covers identifier/reason/payload validation, persistence durability tiers and
//! lease domain separation, audited demotion rules, hash-chained `AutoSaveCheckpoint`
//! validation, offline `verify_replay_tape` integrity, and deterministic seek plans.

use id_core::game_persistence::{
    AutoSaveCheckpoint, GamePersistenceError, InstancePersistencePolicy, MAX_IDENTIFIER_BYTES,
    MAX_REASON_BYTES, PolicyTransitionKind, PolicyTransitionRecord, ReplayFrame, ReplayHeader,
    ReplaySegmentSummary, compute_replay_segment_root, plan_replay_seek_by_seq,
    plan_replay_seek_by_tick, validate_autosave_payload, validate_identifier, validate_reason,
    verify_replay_tape,
};
use id_core::jini_lease::LeaseDomain;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_header() -> ReplayHeader {
    ReplayHeader {
        instance_id: "roc-arcade-match-1".to_owned(),
        app_id: "roc-chess".to_owned(),
        app_version: "1.2.0".to_owned(),
        world_id: "world-arcade-1".to_owned(),
        initial_seed: 9_001,
        initial_state_blake3: *blake3::hash(b"initial-state-v1").as_bytes(),
        players: vec!["player-alpha".to_owned(), "player-beta".to_owned()],
        started_at_mono_ms: 10_000,
        keyframe_interval: 2,
    }
}

#[test]
fn identifier_reason_and_payload_validators_enforce_bounds() -> TestResult {
    validate_identifier("instance_id", "match_01:v2.0-beta")?;
    assert!(matches!(
        validate_identifier("instance_id", ""),
        Err(GamePersistenceError::InvalidField {
            field: "instance_id",
            ..
        })
    ));
    assert!(matches!(
        validate_identifier("instance_id", "."),
        Err(GamePersistenceError::InvalidField { .. })
    ));
    assert!(matches!(
        validate_identifier("instance_id", "a..b"),
        Err(GamePersistenceError::InvalidField { .. })
    ));
    assert!(matches!(
        validate_identifier("instance_id", &"x".repeat(MAX_IDENTIFIER_BYTES + 1)),
        Err(GamePersistenceError::InvalidField { .. })
    ));

    validate_reason("reason", "promote tournament finals")?;
    assert!(matches!(
        validate_reason("reason", "   "),
        Err(GamePersistenceError::InvalidField {
            field: "reason",
            ..
        })
    ));
    assert!(matches!(
        validate_reason("reason", "bad\x07control"),
        Err(GamePersistenceError::InvalidField { .. })
    ));
    assert!(matches!(
        validate_reason("reason", &"r".repeat(MAX_REASON_BYTES + 1)),
        Err(GamePersistenceError::InvalidField { .. })
    ));

    validate_autosave_payload(b"state-snapshot")?;
    assert_eq!(
        validate_autosave_payload(&[]),
        Err(GamePersistenceError::EmptyAutosavePayload)
    );
    Ok(())
}

#[test]
fn persistence_policy_tiers_lease_domains_and_transitions() -> TestResult {
    let ephemeral = InstancePersistencePolicy::default_ephemeral();
    let autosaved = InstancePersistencePolicy::default_autosaved();
    let pinned = InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "archive championship".to_owned(),
        pinned_by: [0x33; 32],
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    };

    assert_eq!(ephemeral.tier_rank(), 0);
    assert_eq!(autosaved.tier_rank(), 1);
    assert_eq!(pinned.tier_rank(), 2);
    assert_eq!(
        ephemeral.require_durability_lease_domain(),
        Ok(LeaseDomain::WorldSession)
    );
    assert_eq!(
        autosaved.require_durability_lease_domain(),
        Err(GamePersistenceError::LocalOwnershipCannotExpire {
            policy: "auto_saved",
        })
    );
    assert_eq!(
        pinned.require_durability_lease_domain(),
        Err(GamePersistenceError::LocalOwnershipCannotExpire {
            policy: "pinned_permanent",
        })
    );
    assert_eq!(
        autosaved.writer_liveness_lease_domain(),
        LeaseDomain::WriteEpoch
    );
    assert!(pinned.is_pinned_permanent());

    let promo = PolicyTransitionRecord::new(
        "inst-1",
        1,
        ephemeral.clone(),
        autosaved.clone(),
        "enable crash-safe autosave",
        [0x11; 32],
        false,
        1_000,
    )?;
    assert_eq!(promo.kind, PolicyTransitionKind::Promote);

    let denied_demote = PolicyTransitionRecord::new(
        "inst-1",
        2,
        pinned.clone(),
        autosaved.clone(),
        "unpin without flag",
        [0x11; 32],
        false,
        2_000,
    );
    assert_eq!(
        denied_demote,
        Err(GamePersistenceError::DemotionNotAuthorized {
            from: "pinned_permanent",
            to: "auto_saved",
        })
    );

    let allowed_demote = PolicyTransitionRecord::new(
        "inst-1",
        2,
        pinned,
        autosaved,
        "operator audited unpin",
        [0x11; 32],
        true,
        2_000,
    )?;
    assert_eq!(allowed_demote.kind, PolicyTransitionKind::AuditedDemote);
    Ok(())
}

#[test]
fn autosave_checkpoint_chain_enforces_epoch_seq_digest_and_monotonicity() -> TestResult {
    let state1 = *blake3::hash(b"tick-10").as_bytes();
    let cp1 = AutoSaveCheckpoint {
        instance_id: "inst-cp".to_owned(),
        app_id: "roc-game".to_owned(),
        seq: 1,
        tick: 10,
        schema_version: 1,
        state_blake3: state1,
        prev_checkpoint_blake3: None,
        write_lease_epoch: 3,
        saved_at_mono_ms: 5_000,
        payload_blob_id: state1,
        milestone: false,
    };
    cp1.validate_next(None)?;

    let state2 = *blake3::hash(b"tick-20").as_bytes();
    let cp2 = AutoSaveCheckpoint {
        instance_id: "inst-cp".to_owned(),
        app_id: "roc-game".to_owned(),
        seq: 2,
        tick: 20,
        schema_version: 1,
        state_blake3: state2,
        prev_checkpoint_blake3: Some(cp1.checkpoint_digest()),
        write_lease_epoch: 3,
        saved_at_mono_ms: 6_000,
        payload_blob_id: state2,
        milestone: true,
    };
    cp2.validate_next(Some(&cp1))?;

    let mut stale_epoch = cp2.clone();
    stale_epoch.write_lease_epoch = 2;
    assert_eq!(
        stale_epoch.validate_next(Some(&cp1)),
        Err(GamePersistenceError::StaleWriteEpoch {
            presented: 2,
            active: 3,
        })
    );

    let mut broken_link = cp2.clone();
    broken_link.prev_checkpoint_blake3 = Some([0xFF; 32]);
    assert_eq!(
        broken_link.validate_next(Some(&cp1)),
        Err(GamePersistenceError::CheckpointChainBroken)
    );

    let mut bad_blob = cp2.clone();
    bad_blob.payload_blob_id = [0xAA; 32];
    assert_eq!(
        bad_blob.validate_next(Some(&cp1)),
        Err(GamePersistenceError::CheckpointBlobDigestMismatch)
    );

    let mut tick_regression = cp2;
    tick_regression.tick = 9;
    assert_eq!(
        tick_regression.validate_next(Some(&cp1)),
        Err(GamePersistenceError::CheckpointRegression { field: "tick" })
    );
    Ok(())
}

#[test]
fn replay_tape_verification_and_seek_planning_work_end_to_end() -> TestResult {
    let header = sample_header();
    let kf0_bytes = b"keyframe-state-0".to_vec();
    let kf0_hash = *blake3::hash(&kf0_bytes).as_bytes();
    let state1_hash = *blake3::hash(b"state-1").as_bytes();
    let kf2_bytes = b"keyframe-state-2".to_vec();
    let kf2_hash = *blake3::hash(&kf2_bytes).as_bytes();
    let state3_hash = *blake3::hash(b"state-3").as_bytes();

    let frames = vec![
        ReplayFrame {
            seq: 0,
            tick: 1,
            recorded_at_mono_ms: 10_100,
            actor_id: "player-alpha".to_owned(),
            action_json: "{\"move\":\"e2e4\"}".to_owned(),
            post_state_blake3: kf0_hash,
            keyframe_blob_id: Some(kf0_hash),
        },
        ReplayFrame {
            seq: 1,
            tick: 2,
            recorded_at_mono_ms: 10_200,
            actor_id: "player-beta".to_owned(),
            action_json: "{\"move\":\"e7e5\"}".to_owned(),
            post_state_blake3: state1_hash,
            keyframe_blob_id: None,
        },
        ReplayFrame {
            seq: 2,
            tick: 4,
            recorded_at_mono_ms: 10_400,
            actor_id: "player-alpha".to_owned(),
            action_json: "{\"move\":\"g1f3\"}".to_owned(),
            post_state_blake3: kf2_hash,
            keyframe_blob_id: Some(kf2_hash),
        },
        ReplayFrame {
            seq: 3,
            tick: 6,
            recorded_at_mono_ms: 10_600,
            actor_id: "player-beta".to_owned(),
            action_json: "{\"move\":\"b8c6\"}".to_owned(),
            post_state_blake3: state3_hash,
            keyframe_blob_id: None,
        },
    ];

    let seg0_root = compute_replay_segment_root(&header, 0, None, &frames[0..2]);
    let seg1_root = compute_replay_segment_root(&header, 1, Some(seg0_root), &frames[2..4]);
    let segments = vec![
        ReplaySegmentSummary {
            segment_seq: 0,
            first_frame_seq: 0,
            last_frame_seq: 1,
            frame_count: 2,
            start_mono_ms: 10_100,
            end_mono_ms: 10_200,
            prev_segment_root: None,
            segment_root: seg0_root,
            audit_blob_id: None,
        },
        ReplaySegmentSummary {
            segment_seq: 1,
            first_frame_seq: 2,
            last_frame_seq: 3,
            frame_count: 2,
            start_mono_ms: 10_400,
            end_mono_ms: 10_600,
            prev_segment_root: Some(seg0_root),
            segment_root: seg1_root,
            audit_blob_id: None,
        },
    ];

    let resolver = |digest: [u8; 32]| -> Option<Vec<u8>> {
        if digest == kf0_hash {
            Some(kf0_bytes.clone())
        } else if digest == kf2_hash {
            Some(kf2_bytes.clone())
        } else {
            None
        }
    };

    let report = verify_replay_tape(&header, &frames, &segments, resolver)?;
    assert_eq!(report.frame_count, 4);
    assert_eq!(report.segment_count, 2);
    assert_eq!(report.keyframe_count, 2);
    assert_eq!(report.final_state_blake3, state3_hash);
    assert_eq!(report.head_segment_root, Some(seg1_root));

    let seek_seq = plan_replay_seek_by_seq(&frames, 3)?;
    assert_eq!(seek_seq.target_seq, 3);
    assert_eq!(seek_seq.target_tick, 6);
    assert_eq!(seek_seq.base_keyframe_seq, Some(2));
    assert_eq!(seek_seq.base_keyframe_blob_id, Some(kf2_hash));
    assert_eq!(seek_seq.tail_frames.len(), 1);
    assert_eq!(seek_seq.tail_frames[0].seq, 3);

    let seek_tick = plan_replay_seek_by_tick(&frames, 3)?;
    assert_eq!(seek_tick.target_seq, 1);
    assert_eq!(seek_tick.base_keyframe_seq, Some(0));
    assert_eq!(seek_tick.tail_frames.len(), 1);
    assert_eq!(seek_tick.tail_frames[0].seq, 1);

    assert!(matches!(
        plan_replay_seek_by_seq(&frames, 99),
        Err(GamePersistenceError::SeekTargetOutOfRange { .. })
    ));
    assert!(matches!(
        plan_replay_seek_by_tick(&frames, 0),
        Err(GamePersistenceError::SeekTargetOutOfRange { .. })
    ));
    assert_eq!(
        plan_replay_seek_by_seq(&[], 0),
        Err(GamePersistenceError::ReplayEmpty)
    );
    Ok(())
}
