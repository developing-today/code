//! Property-based edge-case tests for [`id_worlds::creator_announcements`].
//!
//! Exercises announcement validation boundaries, content-addressed ID
//! determinism and idempotent scheduling, cancellation state guards,
//! due-time evaluation with lateness/skip/delivery-retry semantics, and
//! JSONL disk persistence with corruption rejection.

use id_worlds::creator_announcements::{
    ANNOUNCEMENTS_FILE, Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLog,
    AnnouncementState, AnnouncementSubject, AuthorWorlds, EvaluationOutcome, MAX_MESSAGE_BYTES,
    MAX_WORLD_ID_BYTES, NO_DELIVERY_REASON, NoDelivery, ON_TIME_GRACE_MS,
};
use id_worlds::world::Records;
use proptest::prelude::*;

const BASE_NOW_MS: u64 = 1_795_000_000_000;

#[derive(Default)]
struct ToggleDelivery {
    refuse: bool,
    delivered: Vec<String>,
}

impl AnnouncementDelivery for ToggleDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        if self.refuse {
            return Err("channel offline".to_owned());
        }
        self.delivered.push(id.to_owned());
        Ok(())
    }
}

fn worlds_holding(world_id: &str) -> Result<AuthorWorlds, String> {
    let mut worlds = AuthorWorlds::new();
    worlds
        .hold(world_id, &Records::new())
        .map_err(|err| format!("hold world {world_id:?}: {err}"))?;
    Ok(worlds)
}

proptest! {
    #[test]
    fn announcement_validation_boundaries_and_idempotent_schedule(
        world_id in "[a-z0-9_-]{1,32}",
        message in "[a-zA-Z0-9][a-zA-Z0-9 .,!?_-]{0,96}",
        delay_ms in 0_u64..=10_000_000,
    ) {
        let worlds = match worlds_holding(&world_id) {
            Ok(w) => w,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };
        let due_at = BASE_NOW_MS + delay_ms;
        let subject = AnnouncementSubject::World {
            world_id: world_id.clone(),
        };

        // Content address is deterministic 64-lowercase-hex.
        let ann = Announcement {
            subject: subject.clone(),
            message: message.clone(),
            due_at_ms: due_at,
            scheduled_at_ms: BASE_NOW_MS,
        };
        let id1 = match ann.id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("id1: {err}"))),
        };
        let id2 = match ann.id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("id2: {err}"))),
        };
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(id1.len(), 64);
        prop_assert!(id1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Scheduling the same announcement twice is idempotent and appends once.
        let mut log = AnnouncementLog::new();
        let first = match log.schedule(subject.clone(), &message, due_at, &worlds, BASE_NOW_MS, None) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule 1: {err}"))),
        };
        let second = match log.schedule(subject.clone(), &message, due_at, &worlds, BASE_NOW_MS, None) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule 2: {err}"))),
        };
        prop_assert_eq!(first, id1.clone());
        prop_assert_eq!(second, id1);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.lines().len(), 1);

        // Exact MAX_MESSAGE_BYTES succeeds; +1 and whitespace-only fail.
        let exact_msg = "x".repeat(MAX_MESSAGE_BYTES);
        prop_assert!(
            log.schedule(subject.clone(), &exact_msg, due_at + 1, &worlds, BASE_NOW_MS, None)
                .is_ok()
        );
        let over_msg = "x".repeat(MAX_MESSAGE_BYTES + 1);
        prop_assert!(matches!(
            log.schedule(subject.clone(), &over_msg, due_at + 2, &worlds, BASE_NOW_MS, None),
            Err(AnnouncementError::Malformed(_))
        ));
        prop_assert!(matches!(
            log.schedule(subject.clone(), "   \t\n ", due_at + 3, &worlds, BASE_NOW_MS, None),
            Err(AnnouncementError::Malformed(_))
        ));

        // Due time before now_ms fails.
        prop_assert!(matches!(
            log.schedule(subject, &message, BASE_NOW_MS - 1, &worlds, BASE_NOW_MS, None),
            Err(AnnouncementError::Malformed(_))
        ));

        // Empty and over-cap world IDs fail AuthorWorlds::hold.
        let mut bad_worlds = AuthorWorlds::new();
        prop_assert!(matches!(
            bad_worlds.hold("", &Records::new()),
            Err(AnnouncementError::Malformed(_))
        ));
        let long_world = "w".repeat(MAX_WORLD_ID_BYTES + 1);
        prop_assert!(matches!(
            bad_worlds.hold(&long_world, &Records::new()),
            Err(AnnouncementError::Malformed(_))
        ));
    }

    #[test]
    fn schedule_cancel_and_not_scheduled_guards(
        world_id in "[a-z0-9_-]{1,24}",
        message in "[a-zA-Z0-9]{1,32}",
        delay_ms in 10_u64..=100_000,
    ) {
        let worlds = match worlds_holding(&world_id) {
            Ok(w) => w,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };
        let mut log = AnnouncementLog::new();

        // Unpublished world is rejected.
        let other_subject = AnnouncementSubject::World {
            world_id: format!("{world_id}-other"),
        };
        prop_assert!(matches!(
            log.schedule(other_subject, &message, BASE_NOW_MS + delay_ms, &worlds, BASE_NOW_MS, None),
            Err(AnnouncementError::NotPublished(_))
        ));
        prop_assert!(log.is_empty());

        // Cancelling an unknown ID returns Unknown.
        prop_assert!(matches!(
            log.cancel("deadbeef", BASE_NOW_MS, None),
            Err(AnnouncementError::Unknown(_))
        ));

        let subject = AnnouncementSubject::World { world_id };
        let id = match log.schedule(subject, &message, BASE_NOW_MS + delay_ms, &worlds, BASE_NOW_MS, None) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule: {err}"))),
        };

        // First cancel succeeds; second cancel fails with NotScheduled.
        prop_assert!(log.cancel(&id, BASE_NOW_MS + 1, None).is_ok());
        let cancelled_state = log.get(&id).map(|e| &e.state);
        let is_cancelled = matches!(
            cancelled_state,
            Some(AnnouncementState::Cancelled { at_ms }) if *at_ms == BASE_NOW_MS + 1
        );
        prop_assert!(is_cancelled);
        let second_cancel = log.cancel(&id, BASE_NOW_MS + 2, None);
        let is_not_scheduled = matches!(
            second_cancel,
            Err(AnnouncementError::NotScheduled { state: "cancelled", .. })
        );
        prop_assert!(is_not_scheduled);
    }

    #[test]
    fn evaluate_due_time_lateness_retry_and_skip(
        delay_ms in 10_u64..=50_000,
        late_by in 0_u64..=(ON_TIME_GRACE_MS * 3),
        unpublish_before_due in any::<bool>(),
    ) {
        let mut worlds = match worlds_holding("quiz-hall") {
            Ok(w) => w,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };
        let mut log = AnnouncementLog::new();
        let due_at = BASE_NOW_MS + delay_ms;
        let subject = AnnouncementSubject::World {
            world_id: "quiz-hall".to_owned(),
        };
        let id = match log.schedule(subject, "launch notice", due_at, &worlds, BASE_NOW_MS, None) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule: {err}"))),
        };

        // Before due time, nothing fires.
        let mut no_delivery = NoDelivery;
        let early = match log.evaluate(due_at - 1, &worlds, &mut no_delivery, None) {
            Ok(o) => o,
            Err(err) => return Err(TestCaseError::fail(format!("early eval: {err}"))),
        };
        prop_assert!(early.is_empty());
        prop_assert_eq!(log.get(&id).map(|e| &e.state), Some(&AnnouncementState::Scheduled));

        let eval_at = due_at + late_by;
        if unpublish_before_due {
            worlds.release("quiz-hall");
            let skipped = match log.evaluate(eval_at, &worlds, &mut no_delivery, None) {
                Ok(o) => o,
                Err(err) => return Err(TestCaseError::fail(format!("skip eval: {err}"))),
            };
            prop_assert_eq!(skipped, vec![EvaluationOutcome::Skipped { id: id.clone() }]);
            let skipped_state = log.get(&id).map(|e| &e.state);
            let is_skipped = matches!(
                skipped_state,
                Some(AnnouncementState::Skipped { at_ms, .. }) if *at_ms == eval_at
            );
            prop_assert!(is_skipped);
        } else {
            // Fire with NoDelivery -> FiredDeliveryPending with exact late_by_ms.
            let first = match log.evaluate(eval_at, &worlds, &mut no_delivery, None) {
                Ok(o) => o,
                Err(err) => return Err(TestCaseError::fail(format!("fire eval: {err}"))),
            };
            prop_assert_eq!(
                first,
                vec![EvaluationOutcome::FiredDeliveryPending {
                    id: id.clone(),
                    late_by_ms: late_by,
                    reason: NO_DELIVERY_REASON.to_owned(),
                }]
            );
            if let Some(entry) = log.get(&id) {
                prop_assert_eq!(entry.state.is_late(), late_by > ON_TIME_GRACE_MS);
            }

            // Retry with refusing channel -> StillPending.
            let mut channel = ToggleDelivery {
                refuse: true,
                delivered: Vec::new(),
            };
            let retry = match log.evaluate(eval_at + 10, &worlds, &mut channel, None) {
                Ok(o) => o,
                Err(err) => return Err(TestCaseError::fail(format!("retry eval: {err}"))),
            };
            prop_assert_eq!(
                retry,
                vec![EvaluationOutcome::StillPending {
                    id: id.clone(),
                    reason: "channel offline".to_owned(),
                }]
            );

            // Channel recovers -> Delivered; subsequent evaluation does nothing.
            channel.refuse = false;
            let delivered = match log.evaluate(eval_at + 20, &worlds, &mut channel, None) {
                Ok(o) => o,
                Err(err) => return Err(TestCaseError::fail(format!("deliver eval: {err}"))),
            };
            prop_assert_eq!(delivered, vec![EvaluationOutcome::Delivered { id: id.clone() }]);
            prop_assert_eq!(&channel.delivered, &vec![id.clone()]);

            let idle = match log.evaluate(eval_at + 30, &worlds, &mut channel, None) {
                Ok(o) => o,
                Err(err) => return Err(TestCaseError::fail(format!("idle eval: {err}"))),
            };
            prop_assert!(idle.is_empty());
        }
    }

    #[test]
    fn disk_persistence_roundtrip_and_corruption_rejection(
        delays in proptest::collection::vec(10_u64..=50_000, 1..=5),
    ) {
        let dir = match tempfile::tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir: {err}"))),
        };
        let worlds = match worlds_holding("quiz-hall") {
            Ok(w) => w,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };
        let mut log = AnnouncementLog::new();
        for (idx, delay) in delays.iter().enumerate() {
            let subject = AnnouncementSubject::World {
                world_id: "quiz-hall".to_owned(),
            };
            let msg = format!("announcement #{idx}");
            if let Err(err) = log.schedule(
                subject,
                &msg,
                BASE_NOW_MS + *delay,
                &worlds,
                BASE_NOW_MS,
                Some(dir.path()),
            ) {
                return Err(TestCaseError::fail(format!("schedule {idx}: {err}")));
            }
        }

        let mut channel = ToggleDelivery::default();
        if let Err(err) = log.evaluate(BASE_NOW_MS + 25_000, &worlds, &mut channel, Some(dir.path())) {
            return Err(TestCaseError::fail(format!("evaluate: {err}")));
        }

        // entries() is ordered by (due_at_ms, id).
        let entries = log.entries();
        for pair in entries.windows(2) {
            prop_assert!(
                (pair[0].announcement.due_at_ms, &pair[0].id)
                    <= (pair[1].announcement.due_at_ms, &pair[1].id)
            );
        }

        // Reload matches live log identically.
        let reloaded = match AnnouncementLog::load(dir.path()) {
            Ok(l) => l,
            Err(err) => return Err(TestCaseError::fail(format!("load: {err}"))),
        };
        prop_assert_eq!(reloaded, log);

        // Appending a sequence-gap line causes load to fail.
        let path = dir.path().join(ANNOUNCEMENTS_FILE);
        if let Ok(mut text) = std::fs::read_to_string(&path) {
            text.push_str("{\"sequence\":9999,\"event\":{\"event\":\"cancelled\",\"id\":\"ab\",\"at_ms\":1}}\n");
            if std::fs::write(&path, text).is_ok() {
                prop_assert!(AnnouncementLog::load(dir.path()).is_err());
            }
        }
    }
}
