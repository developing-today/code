//! Property-based audit tests for [`id_worlds::instance_persistence`].
//!
//! Exercises:
//! - Pass 4 [`OwnershipScope`] / [`InstancePersistenceClass`] conversions,
//!   zero-actor and whitespace-reason fallbacks, and saturation arithmetic;
//! - [`AutoSaveScheduler`] `WriteEpoch` monotonic fencing, tick/time debounce
//!   boundaries, forced milestones, cross-instance isolation, and M1
//!   [`DrainCheckpointHook`] handling;
//! - [`ReplayRecorder`] keyframe cadence clamping, automatic segment sealing,
//!   idempotent `flush_segment`, BLAKE3 post-state digests, and restart resume;
//! - [`validate_hosted_backup_url`] fail-closed TLS/loopback/credential/query/
//!   fragment/backslash/control-character enforcement;
//! - [`HostedBackupSyncClient`] construction and pre-network `backup_id`
//!   validation in `pull_backup`.

use id_caps::lease_policy::{LeasePolicyError, OwnershipScope};
use id_core::game_persistence::{
    GamePersistenceError, InstancePersistencePolicy, ReplayHeader,
};
use id_store::instance_persistence::GamePersistenceStore;
use id_worlds::instance_persistence::{
    AutoSaveScheduler, HostedBackupSyncClient, ReplayRecorder, WorldPersistenceError,
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::{DrainCheckpointHook, InstancePersistenceClass};
use proptest::prelude::*;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

fn arb_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,10}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_pool_class_conversions_fallbacks_and_saturation(
        instance_id in arb_slug(),
        interval_secs in prop_oneof![
            Just(0_u64),
            1_u64..=86_400_u64,
            Just(u64::MAX),
        ],
        interval_ms in prop_oneof![
            Just(0_u64),
            1_u64..=999_u64,
            1_000_u64..=3_600_000_u64,
        ],
        actor in any::<[u8; 32]>(),
        use_zero_actor in any::<bool>(),
        whitespace_reason in any::<bool>(),
        non_empty_reason in "[a-z0-9_-]{1,24}",
    ) {
        // Ephemeral round-trip & ownership scope.
        let eph = InstancePersistencePolicy::default_ephemeral();
        prop_assert_eq!(
            policy_durability_ownership_scope(&eph),
            OwnershipScope::WorldSession
        );
        prop_assert!(assert_policy_ownership_invariant(&eph).is_ok());
        let eph_class = policy_to_pool_class(&eph, &instance_id);
        prop_assert_eq!(&eph_class, &InstancePersistenceClass::Ephemeral);
        let eph_back = pool_class_to_default_policy(&eph_class, actor);
        prop_assert_eq!(
            policy_durability_ownership_scope(&eph_back),
            OwnershipScope::WorldSession
        );

        // AutoSaved clamping and saturation arithmetic.
        let auto_class = InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: interval_secs,
        };
        let auto_policy = pool_class_to_default_policy(&auto_class, actor);
        prop_assert_eq!(
            policy_durability_ownership_scope(&auto_policy),
            OwnershipScope::LocalOwner
        );
        prop_assert!(assert_policy_ownership_invariant(&auto_policy).is_ok());
        if let InstancePersistencePolicy::AutoSaved {
            autosave_interval_ms,
            ..
        } = auto_policy
        {
            prop_assert_eq!(
                autosave_interval_ms,
                interval_secs.max(1).saturating_mul(1_000)
            );
        } else {
            return Err(TestCaseError::fail("expected AutoSaved policy"));
        }

        let custom_auto = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 10,
            autosave_interval_ms: interval_ms,
            keep_latest_checkpoints: 3,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 1_000,
        };
        if let InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs,
        } = policy_to_pool_class(&custom_auto, &instance_id)
        {
            prop_assert_eq!(checkpoint_interval_secs, (interval_ms / 1_000).max(1));
        } else {
            return Err(TestCaseError::fail("expected AutoSaved pool class"));
        }

        // PinnedPermanent zero-actor & whitespace-reason fallbacks.
        let passed_actor = if use_zero_actor { [0_u8; 32] } else { actor };
        let passed_pin_id = if whitespace_reason {
            "   \t ".to_owned()
        } else {
            non_empty_reason.clone()
        };
        let perm_class = InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: passed_pin_id,
            lease_id: None,
        };
        let perm_policy = pool_class_to_default_policy(&perm_class, passed_actor);
        prop_assert_eq!(
            policy_durability_ownership_scope(&perm_policy),
            OwnershipScope::LocalOwner
        );
        prop_assert_eq!(
            OwnershipScope::LocalOwner.require_lease_domain(),
            Err(LeasePolicyError::LocalOwnershipCannotExpire {
                scope: OwnershipScope::LocalOwner
            })
        );
        prop_assert!(assert_policy_ownership_invariant(&perm_policy).is_ok());
        if let InstancePersistencePolicy::PinnedPermanent {
            pin_reason,
            pinned_by,
            ..
        } = &perm_policy
        {
            if whitespace_reason {
                prop_assert_eq!(pin_reason.as_str(), "pool-pinned-permanent");
            } else {
                prop_assert_eq!(pin_reason.as_str(), non_empty_reason.as_str());
            }
            if passed_actor == [0_u8; 32] {
                prop_assert_eq!(*pinned_by, [1_u8; 32]);
            } else {
                prop_assert_eq!(*pinned_by, passed_actor);
            }
        } else {
            return Err(TestCaseError::fail("expected PinnedPermanent policy"));
        }

        let back_class = policy_to_pool_class(&perm_policy, &instance_id);
        prop_assert_eq!(
            back_class,
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: format!("permanent:{instance_id}"),
                lease_id: None,
            }
        );
    }

    #[test]
    fn prop_autosave_scheduler_fencing_debounce_and_drain_hook(
        instance_id in arb_slug(),
        other_id in arb_slug(),
        every_ticks in 2_u64..=50_u64,
        interval_ms in 100_u64..=10_000_u64,
        base_epoch in 1_u64..=100_u64,
        epoch_bump in 1_u64..=50_u64,
        drain_seq in 100_u64..=500_u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(instance_id != other_id);
        let store = GamePersistenceStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("in_memory store failed: {err}")))?;
        let policy = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: every_ticks,
            autosave_interval_ms: interval_ms,
            keep_latest_checkpoints: 4,
            keep_replay: true,
            backup_to_hosted: false,
            retention_grace_ms: 1_000,
        };
        store
            .create_instance(&instance_id, "game", "world-a", policy.clone(), base_epoch, 100)
            .map_err(|err| TestCaseError::fail(format!("create_instance failed: {err}")))?;

        let mut sched = AutoSaveScheduler::new();

        // Zero write_lease_epoch is always refused fail-closed.
        let zero_err = sched.set_write_lease_epoch(&instance_id, 0);
        prop_assert!(matches!(
            zero_err,
            Err(WorldPersistenceError::Contract(
                GamePersistenceError::StaleWriteEpoch {
                    presented: 0,
                    active: 1
                }
            ))
        ), "expected StaleWriteEpoch presented 0");

        // Initial save is due before any checkpoint exists.
        prop_assert!(sched.is_due(&instance_id, &policy, 1, 1_000));
        let first = sched
            .maybe_autosave(&store, &instance_id, 1, 1, base_epoch, &payload, false, 1_000)
            .map_err(|err| TestCaseError::fail(format!("initial maybe_autosave failed: {err}")))?;
        prop_assert!(first.is_some());

        // Strictly below both tick and time thresholds => debounced (Ok(None)).
        let sub_tick = 1_u64.saturating_add(every_ticks.saturating_sub(1));
        let sub_time = 1_000_u64.saturating_add(interval_ms.saturating_sub(1));
        prop_assert!(!sched.is_due(&instance_id, &policy, sub_tick, sub_time));
        let skipped = sched
            .maybe_autosave(&store, &instance_id, sub_tick, 1, base_epoch, &payload, false, sub_time)
            .map_err(|err| TestCaseError::fail(format!("debounced maybe_autosave failed: {err}")))?;
        prop_assert!(skipped.is_none());

        // Reaching tick cadence alone makes save due.
        let due_tick = 1_u64.saturating_add(every_ticks);
        prop_assert!(sched.is_due(&instance_id, &policy, due_tick, sub_time));
        let by_tick = sched
            .maybe_autosave(&store, &instance_id, due_tick, 1, base_epoch, &payload, false, sub_time)
            .map_err(|err| TestCaseError::fail(format!("tick-due maybe_autosave failed: {err}")))?;
        prop_assert!(by_tick.is_some());

        // Reaching time cadence alone makes save due.
        let due_time = sub_time.saturating_add(interval_ms);
        prop_assert!(sched.is_due(&instance_id, &policy, due_tick, due_time));

        // Advancing epoch succeeds; regressing epoch fails closed; other_id remains isolated.
        let higher_epoch = base_epoch.saturating_add(epoch_bump);
        sched
            .set_write_lease_epoch(&instance_id, higher_epoch)
            .map_err(|err| TestCaseError::fail(format!("epoch advance failed: {err}")))?;
        let regressed = sched.set_write_lease_epoch(&instance_id, base_epoch);
        prop_assert!(matches!(
            regressed,
            Err(WorldPersistenceError::Contract(
                GamePersistenceError::StaleWriteEpoch {
                    presented,
                    active,
                }
            )) if presented == base_epoch && active == higher_epoch
        ), "expected StaleWriteEpoch");
        prop_assert!(sched.set_write_lease_epoch(&other_id, 1).is_ok());

        // DrainCheckpointHook forces a milestone checkpoint even inside debounce window.
        let hook = DrainCheckpointHook {
            world_name: "world-a".to_owned(),
            instance_id: instance_id.clone(),
            last_sequence: drain_seq,
            graph_head: [0x5a_u8; 32],
        };
        let cp = sched
            .handle_drain_checkpoint_hook(&store, &hook, 1, higher_epoch, &payload, sub_time)
            .map_err(|err| TestCaseError::fail(format!("drain hook failed: {err}")))?;
        prop_assert!(cp.milestone);
        prop_assert_eq!(cp.tick, drain_seq);
        prop_assert_eq!(cp.write_lease_epoch, higher_epoch);
    }

    #[test]
    fn prop_replay_recorder_keyframes_sealing_flush_and_resume(
        instance_id in arb_slug(),
        // Header domain starts at 1: ReplayRecorder::start persists the
        // header via init_replay, whose validate() rejects
        // keyframe_interval == 0 (id-store instance_persistence
        // store.rs init_replay -> header.validate()); the recorder's own
        // clamp (instance_persistence/mod.rs:400) governs cadence only.
        raw_kf_interval in 1_u32..=5_u32,
        raw_seg_limit in 0_u64..=6_u64,
        frame_count in 1_u64..=16_u64,
        extra_after_resume in 1_u64..=4_u64,
    ) {
        let store = GamePersistenceStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("in_memory store failed: {err}")))?;
        store
            .create_instance(
                &instance_id,
                "arcade",
                "world-r",
                InstancePersistencePolicy::default_autosaved(),
                1,
                100,
            )
            .map_err(|err| TestCaseError::fail(format!("create_instance failed: {err}")))?;

        let init_bytes = b"init-state-bytes";
        let header = ReplayHeader {
            instance_id: instance_id.clone(),
            app_id: "arcade".to_owned(),
            app_version: "1.0.0".to_owned(),
            world_id: "world-r".to_owned(),
            initial_seed: 42,
            initial_state_blake3: *blake3::hash(init_bytes).as_bytes(),
            players: vec!["p1".to_owned()],
            started_at_mono_ms: 1_000,
            keyframe_interval: raw_kf_interval,
        };

        let clamped_kf = u64::from(raw_kf_interval.max(1));
        let clamped_seg = raw_seg_limit.max(1);

        let mut recorder = ReplayRecorder::start(&store, &header, init_bytes, raw_seg_limit)
            .map_err(|err| TestCaseError::fail(format!("ReplayRecorder::start failed: {err}")))?;
        prop_assert_eq!(recorder.next_seq(), 0);

        let mut auto_sealed = 0_u64;
        let mut expected_kf = 0_u64;
        for seq in 0..frame_count {
            let state = format!("state-{seq}").into_bytes();
            let digest = *blake3::hash(&state).as_bytes();
            let (frame, maybe_seg) = recorder
                .record_action(
                    &store,
                    seq.saturating_add(1),
                    1_000_u64.saturating_add(seq.saturating_mul(16)),
                    "p1",
                    format!(r#"{{"seq":{seq}}}"#),
                    &state,
                    false,
                )
                .map_err(|err| TestCaseError::fail(format!("record_action failed: {err}")))?;
            prop_assert_eq!(frame.seq, seq);
            prop_assert_eq!(frame.post_state_blake3, digest);
            let is_kf = seq.is_multiple_of(clamped_kf);
            prop_assert_eq!(frame.keyframe_blob_id.is_some(), is_kf);
            if is_kf {
                expected_kf = expected_kf.saturating_add(1);
            }
            if maybe_seg.is_some() {
                auto_sealed = auto_sealed.saturating_add(1);
            }
        }
        prop_assert_eq!(recorder.next_seq(), frame_count);
        prop_assert_eq!(auto_sealed, frame_count / clamped_seg);

        // Flush seals any remaining tail and is idempotent afterwards.
        let tail = recorder
            .flush_segment(&store, None)
            .map_err(|err| TestCaseError::fail(format!("flush_segment failed: {err}")))?;
        let had_tail = !frame_count.is_multiple_of(clamped_seg);
        prop_assert_eq!(tail.is_some(), had_tail);
        let second_flush = recorder
            .flush_segment(&store, None)
            .map_err(|err| TestCaseError::fail(format!("second flush_segment failed: {err}")))?;
        prop_assert!(second_flush.is_none());

        let expected_segs = auto_sealed.saturating_add(u64::from(had_tail));
        let verified = store
            .verify_replay(&instance_id)
            .map_err(|err| TestCaseError::fail(format!("verify_replay failed: {err}")))?;
        prop_assert_eq!(verified.frame_count, frame_count);
        prop_assert_eq!(verified.segment_count, expected_segs);
        prop_assert_eq!(verified.keyframe_count, expected_kf);

        // Restarting ReplayRecorder on the same store resumes at next_seq == frame_count.
        let mut resumed = ReplayRecorder::start(&store, &header, init_bytes, raw_seg_limit)
            .map_err(|err| TestCaseError::fail(format!("resumed start failed: {err}")))?;
        prop_assert_eq!(resumed.next_seq(), frame_count);
        for offset in 0..extra_after_resume {
            let seq = frame_count.saturating_add(offset);
            let state = format!("resumed-{seq}").into_bytes();
            let (frame, _seg) = resumed
                .record_action(
                    &store,
                    seq.saturating_add(1),
                    2_000_u64.saturating_add(seq.saturating_mul(16)),
                    "p1",
                    format!(r#"{{"seq":{seq}}}"#),
                    &state,
                    true,
                )
                .map_err(|err| TestCaseError::fail(format!("resumed record_action failed: {err}")))?;
            prop_assert_eq!(frame.seq, seq);
            prop_assert!(frame.keyframe_blob_id.is_some());
        }
        let _ = resumed
            .flush_segment(&store, None)
            .map_err(|err| TestCaseError::fail(format!("resumed flush failed: {err}")))?;
        let verified_after = store
            .verify_replay(&instance_id)
            .map_err(|err| TestCaseError::fail(format!("verify_replay after resume failed: {err}")))?;
        prop_assert_eq!(
            verified_after.frame_count,
            frame_count.saturating_add(extra_after_resume)
        );
    }

    #[test]
    fn prop_validate_hosted_backup_url_fail_closed_matrix(
        host_a in arb_host_label(),
        host_b in arb_host_label(),
        port in 1024_u16..=65_000_u16,
        path_seg in arb_host_label(),
        trailing_slashes in 0_usize..=3_usize,
    ) {
        let slashes = "/".repeat(trailing_slashes);

        // HTTPS with arbitrary domain + optional port/path succeeds and trims trailing slashes.
        let https_raw = format!("  https://{host_a}.{host_b}.example:{port}/{path_seg}{slashes}  ");
        let https_ok = validate_hosted_backup_url(&https_raw)
            .map_err(|err| TestCaseError::fail(format!("valid https rejected: {err}")))?;
        prop_assert_eq!(
            https_ok,
            format!("https://{host_a}.{host_b}.example:{port}/{path_seg}")
        );

        // Loopback HTTP hosts succeed.
        for loopback in ["localhost", "127.0.0.1", "[::1]"] {
            let lb_raw = format!("http://{loopback}:{port}/{path_seg}{slashes}");
            let lb_ok = validate_hosted_backup_url(&lb_raw)
                .map_err(|err| TestCaseError::fail(format!("loopback http rejected: {err}")))?;
            prop_assert_eq!(lb_ok, format!("http://{loopback}:{port}/{path_seg}"));
        }

        // Non-loopback cleartext HTTP is strictly rejected.
        let insecure = format!("http://{host_a}.{host_b}.example:{port}/{path_seg}");
        prop_assert!(matches!(
            validate_hosted_backup_url(&insecure),
            Err(WorldPersistenceError::InvalidHostedUrl { .. })
        ), "expected InvalidHostedUrl");

        // Embedded credentials, query, fragment, backslash, control chars, and non-HTTP schemes fail closed.
        let forbidden = [
            format!("https://user:pass@{host_a}.example"),
            format!("https://{host_a}.example/{path_seg}?k=v"),
            format!("https://{host_a}.example/{path_seg}#frag"),
            format!("https://{host_a}.example\\{path_seg}"),
            format!("https://{host_a}.example/\n{path_seg}"),
            format!("ftp://{host_a}.example/{path_seg}"),
            String::new(),
        ];
        for bad in forbidden {
            prop_assert!(
                matches!(
                    validate_hosted_backup_url(&bad),
                    Err(WorldPersistenceError::InvalidHostedUrl { .. })
                ),
                "expected InvalidHostedUrl for {bad:?}"
            );
        }
    }

    #[test]
    fn prop_hosted_backup_sync_client_rejects_bad_urls_and_backup_ids_pre_network(
        host in arb_host_label(),
        bad_id in prop_oneof![
            Just(String::new()),
            Just(".".to_owned()),
            Just("..".to_owned()),
            Just(".hidden".to_owned()),
            Just("trailing.".to_owned()),
            Just("a..b".to_owned()),
            Just("dir/escape".to_owned()),
            Just("dir\\escape".to_owned()),
            Just("has space".to_owned()),
            Just("a".repeat(129)),
        ],
    ) {
        // Non-loopback http:// rejected at constructor time.
        let bad_url = format!("http://{host}.example:8080");
        prop_assert!(matches!(
            HostedBackupSyncClient::new(&bad_url, None),
            Err(WorldPersistenceError::InvalidHostedUrl { .. })
        ), "expected InvalidHostedUrl");

        // Loopback client validates backup_id before touching the network.
        let client = HostedBackupSyncClient::new("http://127.0.0.1:1/", None)
            .map_err(|err| TestCaseError::fail(format!("loopback client failed: {err}")))?
            .with_max_archive_bytes(1024);
        prop_assert_eq!(client.base_url(), "http://127.0.0.1:1");

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime failed: {err}")))?;
        let out_path = std::path::PathBuf::from("/tmp/never-written.idbundle");
        let pull_res = rt.block_on(client.pull_backup(&bad_id, &out_path, None));
        prop_assert!(
            matches!(pull_res, Err(WorldPersistenceError::InvalidBackupId(_))),
            "expected InvalidBackupId for {bad_id:?}, got {pull_res:?}"
        );
    }
}
