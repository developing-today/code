//! Property-based and boundary audit tests for `id_worlds::creator_announcements`.
//!
//! Covers content-address determinism, scheduling idempotence, due-time and
//! `ON_TIME_GRACE_MS` lateness invariants, subject-publication gating,
//! delivery retry semantics, JSONL replay equivalence, and malformed-log
//! rejection.

use std::collections::BTreeSet;

use id_worlds::creator_announcements::{
    ANNOUNCEMENTS_FILE, Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementEvent,
    AnnouncementLine, AnnouncementLog, AnnouncementState, AnnouncementSubject, EvaluationOutcome,
    MAX_MESSAGE_BYTES, MAX_WORLD_ID_BYTES, NO_DELIVERY_REASON, NoDelivery, ON_TIME_GRACE_MS,
    PublishedSubjects,
};
use proptest::prelude::*;
use tempfile::TempDir;

/// Test-only in-memory set of published world ids.
#[derive(Clone, Debug, Default)]
struct WorldSet {
    worlds: BTreeSet<String>,
}

impl WorldSet {
    fn with_world(world_id: &str) -> Self {
        let mut worlds = BTreeSet::new();
        worlds.insert(world_id.to_owned());
        Self { worlds }
    }

    fn insert(&mut self, world_id: &str) {
        self.worlds.insert(world_id.to_owned());
    }

    fn remove(&mut self, world_id: &str) {
        self.worlds.remove(world_id);
    }
}

impl PublishedSubjects for WorldSet {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        match subject {
            AnnouncementSubject::World { world_id } => self.worlds.contains(world_id),
            AnnouncementSubject::Program { .. } => false,
        }
    }
}

/// Test-only delivery channel that records every accepted announcement id.
#[derive(Clone, Debug, Default)]
struct RecordingDelivery {
    delivered_ids: Vec<String>,
}

impl AnnouncementDelivery for RecordingDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.delivered_ids.push(id.to_owned());
        Ok(())
    }
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,31}"
}

fn arb_message() -> impl Strategy<Value = String> {
    "[A-Za-z0-9][A-Za-z0-9 _.,!?-]{0,127}"
}

proptest! {
    #[test]
    fn prop_schedule_idempotence_and_entries_ordering(
        world_id in arb_world_id(),
        msg_a in arb_message(),
        msg_b in arb_message(),
        now_ms in 1_000_000_u64..1_000_000_000_000_u64,
        delta_a in 0_u64..10_000_000_u64,
        delta_b in 0_u64..10_000_000_u64,
    ) {
        let subjects = WorldSet::with_world(&world_id);
        let due_a = now_ms.saturating_add(delta_a);
        let due_b = now_ms.saturating_add(delta_b);

        let expected = Announcement {
            subject: AnnouncementSubject::World {
                world_id: world_id.clone(),
            },
            message: msg_a.clone(),
            due_at_ms: due_a,
            scheduled_at_ms: now_ms,
        };
        let expected_id = expected
            .id()
            .map_err(|err| TestCaseError::fail(format!("Announcement::id failed: {err}")))?;
        prop_assert_eq!(expected_id.len(), 64);
        prop_assert!(expected_id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let mut log = AnnouncementLog::new();
        let id1 = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: world_id.clone(),
                },
                &msg_a,
                due_a,
                &subjects,
                now_ms,
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("schedule failed: {err}")))?;
        prop_assert_eq!(&id1, &expected_id);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.lines().len(), 1);

        // Re-scheduling the identical announcement is idempotent and appends no line.
        let id1_repeat = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: world_id.clone(),
                },
                &msg_a,
                due_a,
                &subjects,
                now_ms,
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("repeat schedule failed: {err}")))?;
        prop_assert_eq!(&id1_repeat, &id1);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.lines().len(), 1);

        // Schedule a second announcement and verify `(due_at_ms, id)` ordering.
        log.schedule(
            AnnouncementSubject::World { world_id },
            &msg_b,
            due_b,
            &subjects,
            now_ms,
            None,
        )
        .map_err(|err| TestCaseError::fail(format!("second schedule failed: {err}")))?;
        let entries = log.entries();
        for pair in entries.windows(2) {
            let a = pair[0];
            let b = pair[1];
            prop_assert!((a.announcement.due_at_ms, &a.id) <= (b.announcement.due_at_ms, &b.id));
        }
    }

    #[test]
    fn prop_evaluate_due_time_lateness_and_delivery_retry(
        world_id in arb_world_id(),
        message in arb_message(),
        now_ms in 10_000_u64..1_000_000_000_000_u64,
        due_delta in 1_u64..1_000_000_u64,
        late_by in 0_u64..(ON_TIME_GRACE_MS * 3),
        retry_delta in 0_u64..500_000_u64,
    ) {
        let subjects = WorldSet::with_world(&world_id);
        let due_at_ms = now_ms.saturating_add(due_delta);
        let before_due_ms = due_at_ms.saturating_sub(1);
        let fire_at_ms = due_at_ms.saturating_add(late_by);
        let retry_at_ms = fire_at_ms.saturating_add(retry_delta);

        let mut log = AnnouncementLog::new();
        let id = log
            .schedule(
                AnnouncementSubject::World { world_id },
                &message,
                due_at_ms,
                &subjects,
                now_ms,
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("schedule failed: {err}")))?;

        // Never fires before due_at_ms.
        let early_outcomes = log
            .evaluate(before_due_ms, &subjects, &mut NoDelivery, None)
            .map_err(|err| TestCaseError::fail(format!("early evaluate failed: {err}")))?;
        prop_assert!(early_outcomes.is_empty());
        prop_assert_eq!(
            log.get(&id).map(|e| &e.state),
            Some(&AnnouncementState::Scheduled)
        );

        // Fires at fire_at_ms >= due_at_ms with NoDelivery -> FiredDeliveryPending.
        let fire_outcomes = log
            .evaluate(fire_at_ms, &subjects, &mut NoDelivery, None)
            .map_err(|err| TestCaseError::fail(format!("fire evaluate failed: {err}")))?;
        prop_assert_eq!(
            fire_outcomes,
            vec![EvaluationOutcome::FiredDeliveryPending {
                id: id.clone(),
                late_by_ms: late_by,
                reason: NO_DELIVERY_REASON.to_owned(),
            }]
        );
        let entry = log
            .get(&id)
            .ok_or_else(|| TestCaseError::fail("entry missing after firing"))?;
        prop_assert_eq!(entry.state.is_late(), late_by > ON_TIME_GRACE_MS);
        prop_assert_eq!(entry.state.name(), "fired, delivery pending");
        prop_assert_eq!(
            &entry.state,
            &AnnouncementState::Fired {
                fired_at_ms: fire_at_ms,
                late_by_ms: late_by,
                delivered_at_ms: None,
            }
        );

        // Delivery retry succeeds on later evaluation and transitions to Delivered.
        let mut sink = RecordingDelivery::default();
        let retry_outcomes = log
            .evaluate(retry_at_ms, &subjects, &mut sink, None)
            .map_err(|err| TestCaseError::fail(format!("retry evaluate failed: {err}")))?;
        prop_assert_eq!(retry_outcomes, vec![EvaluationOutcome::Delivered { id: id.clone() }]);
        prop_assert_eq!(&sink.delivered_ids, &vec![id.clone()]);
        prop_assert_eq!(
            log.get(&id).map(|e| &e.state),
            Some(&AnnouncementState::Fired {
                fired_at_ms: fire_at_ms,
                late_by_ms: late_by,
                delivered_at_ms: Some(retry_at_ms),
            })
        );

        // Subsequent evaluation after delivery is a no-op.
        let lines_after_delivery = log.lines().len();
        let noop_outcomes = log
            .evaluate(retry_at_ms.saturating_add(1), &subjects, &mut sink, None)
            .map_err(|err| TestCaseError::fail(format!("post-delivery evaluate failed: {err}")))?;
        prop_assert!(noop_outcomes.is_empty());
        prop_assert_eq!(log.lines().len(), lines_after_delivery);
    }

    #[test]
    fn prop_unpublished_subject_rejected_and_unpublish_causes_skip(
        world_id in arb_world_id(),
        message in arb_message(),
        now_ms in 1_000_u64..1_000_000_000_000_u64,
        due_delta in 0_u64..1_000_000_u64,
        eval_extra in 0_u64..1_000_000_u64,
    ) {
        let empty_subjects = WorldSet::default();
        let due_at_ms = now_ms.saturating_add(due_delta);
        let eval_ms = due_at_ms.saturating_add(eval_extra);

        let mut log = AnnouncementLog::new();
        let err = log.schedule(
            AnnouncementSubject::World {
                world_id: world_id.clone(),
            },
            &message,
            due_at_ms,
            &empty_subjects,
            now_ms,
            None,
        );
        prop_assert!(matches!(err, Err(AnnouncementError::NotPublished(_))));
        prop_assert!(log.is_empty());

        // Schedule while published, then unpublish before evaluation.
        let mut subjects = WorldSet::with_world(&world_id);
        let id = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: world_id.clone(),
                },
                &message,
                due_at_ms,
                &subjects,
                now_ms,
                None,
            )
            .map_err(|e| TestCaseError::fail(format!("schedule failed: {e}")))?;

        subjects.remove(&world_id);
        let mut sink = RecordingDelivery::default();
        let outcomes = log
            .evaluate(eval_ms, &subjects, &mut sink, None)
            .map_err(|e| TestCaseError::fail(format!("evaluate failed: {e}")))?;
        prop_assert_eq!(outcomes, vec![EvaluationOutcome::Skipped { id: id.clone() }]);
        prop_assert!(sink.delivered_ids.is_empty());
        // Bind first: prop_assert! stringifies its condition into a format
        // string, where struct-pattern braces are invalid.
        let skipped_at_eval = matches!(
            log.get(&id).map(|e| &e.state),
            Some(AnnouncementState::Skipped { at_ms, .. }) if *at_ms == eval_ms
        );
        prop_assert!(skipped_at_eval);

        // Cancelling a skipped announcement is refused with NotScheduled.
        let cancel_err = log.cancel(&id, eval_ms, None);
        prop_assert_eq!(
            cancel_err,
            Err(AnnouncementError::NotScheduled {
                id,
                state: "skipped",
            })
        );
    }

    #[test]
    fn prop_disk_persistence_jsonl_replay_equivalence(
        items in prop::collection::vec((arb_world_id(), arb_message(), 0_u64..500_000_u64), 1..=5),
        now_ms in 10_000_u64..1_000_000_000_000_u64,
    ) {
        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("TempDir::new failed: {e}")))?;

        let mut subjects = WorldSet::default();
        for (world_id, _, _) in &items {
            subjects.insert(world_id);
        }

        let mut log = AnnouncementLog::new();
        let mut ids = Vec::new();
        let mut max_due = now_ms;
        for (world_id, message, delta) in &items {
            let due = now_ms.saturating_add(*delta);
            if due > max_due {
                max_due = due;
            }
            let id = log
                .schedule(
                    AnnouncementSubject::World {
                        world_id: world_id.clone(),
                    },
                    message,
                    due,
                    &subjects,
                    now_ms,
                    Some(dir.path()),
                )
                .map_err(|e| TestCaseError::fail(format!("schedule to disk failed: {e}")))?;
            ids.push(id);
        }

        // Cancel the first announcement if there are multiple entries and it is scheduled.
        let should_cancel = ids.len() >= 2
            && log
                .get(&ids[0])
                .is_some_and(|e| e.state == AnnouncementState::Scheduled);
        if should_cancel {
            log.cancel(&ids[0], now_ms, Some(dir.path()))
                .map_err(|e| TestCaseError::fail(format!("cancel to disk failed: {e}")))?;
        }

        // Evaluate once with NoDelivery, then deliver with RecordingDelivery.
        let eval_ms = max_due.saturating_add(10);
        log.evaluate(eval_ms, &subjects, &mut NoDelivery, Some(dir.path()))
            .map_err(|e| TestCaseError::fail(format!("evaluate NoDelivery failed: {e}")))?;
        let mut sink = RecordingDelivery::default();
        log.evaluate(eval_ms.saturating_add(5), &subjects, &mut sink, Some(dir.path()))
            .map_err(|e| TestCaseError::fail(format!("evaluate RecordingDelivery failed: {e}")))?;

        let reloaded = AnnouncementLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("AnnouncementLog::load failed: {e}")))?;
        prop_assert_eq!(&reloaded, &log);
        for (idx, line) in reloaded.lines().iter().enumerate() {
            let expected_seq = u64::try_from(idx)
                .map_err(|e| TestCaseError::fail(format!("index conversion failed: {e}")))?
                .saturating_add(1);
            prop_assert_eq!(line.sequence, expected_seq);
        }
    }

    #[test]
    fn prop_validation_rejects_invalid_bounds_without_mutating_log(
        world_id in arb_world_id(),
        message in arb_message(),
        now_ms in 10_u64..1_000_000_000_000_u64,
        before_delta in 1_u64..10_u64,
        ws_len in 0_usize..16_usize,
    ) {
        let subjects = WorldSet::with_world(&world_id);
        let mut log = AnnouncementLog::new();

        // due_at_ms < scheduled_at_ms rejected.
        let past_due = now_ms.saturating_sub(before_delta);
        let res_past = log.schedule(
            AnnouncementSubject::World {
                world_id: world_id.clone(),
            },
            &message,
            past_due,
            &subjects,
            now_ms,
            None,
        );
        prop_assert!(matches!(res_past, Err(AnnouncementError::Malformed(_))));

        // Whitespace-only message rejected.
        let blank = " ".repeat(ws_len);
        let res_blank = log.schedule(
            AnnouncementSubject::World { world_id },
            &blank,
            now_ms,
            &subjects,
            now_ms,
            None,
        );
        prop_assert!(matches!(res_blank, Err(AnnouncementError::Malformed(_))));

        prop_assert!(log.is_empty());
        prop_assert!(log.lines().is_empty());
    }
}

#[test]
fn test_boundary_exact_limits_and_grace_ms() {
    let max_world = "w".repeat(MAX_WORLD_ID_BYTES);
    let over_world = "w".repeat(MAX_WORLD_ID_BYTES + 1);
    let max_msg = "m".repeat(MAX_MESSAGE_BYTES);
    let over_msg = "m".repeat(MAX_MESSAGE_BYTES + 1);

    let mut subjects = WorldSet::with_world(&max_world);
    subjects.insert(&over_world);

    let now_ms = 1_795_000_000_000_u64;
    let mut log = AnnouncementLog::new();

    // Exact MAX_WORLD_ID_BYTES, MAX_MESSAGE_BYTES, and due_at_ms == now_ms accepted.
    let ok_id = log.schedule(
        AnnouncementSubject::World {
            world_id: max_world.clone(),
        },
        &max_msg,
        now_ms,
        &subjects,
        now_ms,
        None,
    );
    assert!(ok_id.is_ok(), "exact boundary limits should be accepted");

    // Over-limit world_id and over-limit message rejected.
    let err_world = log.schedule(
        AnnouncementSubject::World {
            world_id: over_world,
        },
        "ok",
        now_ms,
        &subjects,
        now_ms,
        None,
    );
    assert!(matches!(err_world, Err(AnnouncementError::Malformed(_))));

    let err_msg = log.schedule(
        AnnouncementSubject::World {
            world_id: max_world,
        },
        &over_msg,
        now_ms,
        &subjects,
        now_ms,
        None,
    );
    assert!(matches!(err_msg, Err(AnnouncementError::Malformed(_))));

    // Empty world_id rejected.
    let err_empty_world = log.schedule(
        AnnouncementSubject::World {
            world_id: String::new(),
        },
        "ok",
        now_ms,
        &subjects,
        now_ms,
        None,
    );
    assert!(matches!(
        err_empty_world,
        Err(AnnouncementError::Malformed(_))
    ));

    // Grace-window boundary on AnnouncementState::is_late().
    let on_time = AnnouncementState::Fired {
        fired_at_ms: now_ms + ON_TIME_GRACE_MS,
        late_by_ms: ON_TIME_GRACE_MS,
        delivered_at_ms: None,
    };
    let late = AnnouncementState::Fired {
        fired_at_ms: now_ms + ON_TIME_GRACE_MS + 1,
        late_by_ms: ON_TIME_GRACE_MS + 1,
        delivered_at_ms: None,
    };
    assert!(!on_time.is_late());
    assert!(late.is_late());
}

#[test]
fn test_load_rejects_corrupted_sequence_id_lateness_and_duplicate_keys()
-> Result<(), Box<dyn std::error::Error>> {
    let now_ms = 1_795_000_000_000_u64;
    let announcement = Announcement {
        subject: AnnouncementSubject::World {
            world_id: "world-alpha".to_owned(),
        },
        message: "release ready".to_owned(),
        due_at_ms: now_ms + 1_000,
        scheduled_at_ms: now_ms,
    };
    let valid_id = announcement.id()?;

    // 1. Wrong starting sequence (2 instead of 1).
    let dir1 = TempDir::new()?;
    let bad_seq = AnnouncementLine {
        sequence: 2,
        event: AnnouncementEvent::Scheduled {
            id: valid_id.clone(),
            announcement: announcement.clone(),
        },
    };
    let line1 = serde_json::to_string(&bad_seq)?;
    std::fs::write(dir1.path().join(ANNOUNCEMENTS_FILE), format!("{line1}\n"))?;
    assert!(matches!(
        AnnouncementLog::load(dir1.path()),
        Err(AnnouncementError::Malformed(_))
    ));

    // 2. Tampered content-address id.
    let dir2 = TempDir::new()?;
    let bad_id = AnnouncementLine {
        sequence: 1,
        event: AnnouncementEvent::Scheduled {
            id: "0".repeat(64),
            announcement: announcement.clone(),
        },
    };
    let line2 = serde_json::to_string(&bad_id)?;
    std::fs::write(dir2.path().join(ANNOUNCEMENTS_FILE), format!("{line2}\n"))?;
    assert!(matches!(
        AnnouncementLog::load(dir2.path()),
        Err(AnnouncementError::Malformed(_))
    ));

    // 3. Fired with mismatched late_by_ms.
    let dir3 = TempDir::new()?;
    let sched_line = AnnouncementLine {
        sequence: 1,
        event: AnnouncementEvent::Scheduled {
            id: valid_id.clone(),
            announcement,
        },
    };
    let bad_fired = AnnouncementLine {
        sequence: 2,
        event: AnnouncementEvent::Fired {
            id: valid_id,
            fired_at_ms: now_ms + 1_500,
            late_by_ms: 999,
        },
    };
    let l1 = serde_json::to_string(&sched_line)?;
    let l2 = serde_json::to_string(&bad_fired)?;
    std::fs::write(
        dir3.path().join(ANNOUNCEMENTS_FILE),
        format!("{l1}\n{l2}\n"),
    )?;
    assert!(matches!(
        AnnouncementLog::load(dir3.path()),
        Err(AnnouncementError::Malformed(_))
    ));

    // 4. Duplicate JSON key rejected by id_core::json_unique.
    let dir4 = TempDir::new()?;
    let dup_json = "{\"sequence\":1,\"sequence\":1,\"event\":{\"event\":\"cancelled\",\"id\":\"abc\",\"at_ms\":1}}\n";
    std::fs::write(dir4.path().join(ANNOUNCEMENTS_FILE), dup_json)?;
    assert!(matches!(
        AnnouncementLog::load(dir4.path()),
        Err(AnnouncementError::Malformed(_))
    ));

    Ok(())
}

#[test]
fn test_missing_file_loads_empty_and_cancel_prevents_firing()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = TempDir::new()?;
    let mut log = AnnouncementLog::load(dir.path())?;
    assert!(log.is_empty());

    // Cancelling an unknown id returns Unknown.
    assert_eq!(
        log.cancel("nonexistent-id", 1_000, None),
        Err(AnnouncementError::Unknown("nonexistent-id".to_owned()))
    );

    let subjects = WorldSet::with_world("world-beta");
    let now_ms = 1_795_000_000_000_u64;
    let id = log.schedule(
        AnnouncementSubject::World {
            world_id: "world-beta".to_owned(),
        },
        "scheduled then cancelled",
        now_ms + 500,
        &subjects,
        now_ms,
        Some(dir.path()),
    )?;

    log.cancel(&id, now_ms + 100, Some(dir.path()))?;

    // Second cancel fails with NotScheduled.
    let second_cancel = log.cancel(&id, now_ms + 200, Some(dir.path()));
    assert_eq!(
        second_cancel,
        Err(AnnouncementError::NotScheduled {
            id,
            state: "cancelled",
        })
    );

    // Evaluating past due_at_ms does not fire a cancelled announcement.
    let mut sink = RecordingDelivery::default();
    let outcomes = log.evaluate(now_ms + 1_000, &subjects, &mut sink, Some(dir.path()))?;
    assert!(outcomes.is_empty());
    assert!(sink.delivered_ids.is_empty());

    Ok(())
}
