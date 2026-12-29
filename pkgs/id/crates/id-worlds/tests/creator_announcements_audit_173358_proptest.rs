//! Property-based audit tests for `id_worlds::creator_announcements`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/creator_announcements.rs`.
//! Run: `gemini-id-worlds-audit-20261227-173358` (Refs #20785).

use std::collections::BTreeSet;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLog, AnnouncementState,
    AnnouncementSubject, AuthorWorlds, EvaluationOutcome, MAX_MESSAGE_BYTES, NO_DELIVERY_REASON,
    NoDelivery, ON_TIME_GRACE_MS, PublishedSubjects,
};
use proptest::prelude::*;

struct WorldSet(BTreeSet<String>);

impl PublishedSubjects for WorldSet {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        match subject {
            AnnouncementSubject::World { world_id } => self.0.contains(world_id),
            AnnouncementSubject::Program { .. } => false,
        }
    }
}

struct RecordingDelivery {
    accepted: Vec<String>,
}

impl RecordingDelivery {
    fn new() -> Self {
        Self {
            accepted: Vec::new(),
        }
    }
}

impl AnnouncementDelivery for RecordingDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.accepted.push(id.to_owned());
        Ok(())
    }
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,24}"
}

fn message_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 .,!?_-]{1,80}".prop_filter("non-blank message", |s| !s.trim().is_empty())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_announcement_id_is_deterministic_hex_and_sensitive_to_fields(
        world_id in world_id_strategy(),
        msg_a in message_strategy(),
        msg_b in message_strategy(),
        scheduled_at_ms in 1_000u64..100_000u64,
        delta_ms in 0u64..50_000u64,
    ) {
        let due_at_ms = scheduled_at_ms.saturating_add(delta_ms);
        let a = Announcement {
            subject: AnnouncementSubject::World { world_id: world_id.clone() },
            message: msg_a.clone(),
            due_at_ms,
            scheduled_at_ms,
        };
        let id_first = match a.id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("id failed: {err}"))),
        };
        let id_second = match a.id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("second id failed: {err}"))),
        };
        prop_assert_eq!(&id_first, &id_second);
        prop_assert_eq!(id_first.len(), 64);
        prop_assert!(id_first.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        if msg_a != msg_b {
            let b = Announcement {
                subject: AnnouncementSubject::World { world_id },
                message: msg_b,
                due_at_ms,
                scheduled_at_ms,
            };
            let id_b = match b.id() {
                Ok(id) => id,
                Err(err) => return Err(TestCaseError::fail(format!("id_b failed: {err}"))),
            };
            prop_assert_ne!(id_first, id_b);
        }
    }

    #[test]
    fn prop_schedule_is_idempotent_and_rejects_unpublished_past_due_or_oversized(
        world_id in world_id_strategy(),
        other_world in world_id_strategy(),
        message in message_strategy(),
        now_ms in 10_000u64..100_000u64,
        lead_ms in 1u64..50_000u64,
    ) {
        prop_assume!(world_id != other_world);
        let mut published = BTreeSet::new();
        published.insert(world_id.clone());
        let subjects = WorldSet(published);

        let mut log = AnnouncementLog::new();
        let due_at_ms = now_ms.saturating_add(lead_ms);

        // Empty AuthorWorlds publishes nothing.
        let empty_worlds = AuthorWorlds::new();
        prop_assert!(!empty_worlds.is_published(&AnnouncementSubject::World {
            world_id: world_id.clone(),
        }), "expected the asserted condition to hold");

        // Unpublished subject is refused without mutating the log.
        let unpub_err = log.schedule(
            AnnouncementSubject::World { world_id: other_world },
            &message,
            due_at_ms,
            &subjects,
            now_ms,
            None,
        );
        prop_assert!(matches!(unpub_err, Err(AnnouncementError::NotPublished(_))));
        prop_assert!(log.is_empty());

        // Past-due scheduling is refused without mutating the log.
        let past_err = log.schedule(
            AnnouncementSubject::World { world_id: world_id.clone() },
            &message,
            now_ms.saturating_sub(1),
            &subjects,
            now_ms,
            None,
        );
        prop_assert!(matches!(past_err, Err(AnnouncementError::Malformed(_))));
        prop_assert!(log.is_empty());

        // Oversized message is refused without mutating the log.
        let oversized = "x".repeat(MAX_MESSAGE_BYTES.saturating_add(1));
        let size_err = log.schedule(
            AnnouncementSubject::World { world_id: world_id.clone() },
            &oversized,
            due_at_ms,
            &subjects,
            now_ms,
            None,
        );
        prop_assert!(matches!(size_err, Err(AnnouncementError::Malformed(_))));
        prop_assert!(log.is_empty());

        // Valid schedule is idempotent on identical parameters.
        let id1 = match log.schedule(
            AnnouncementSubject::World { world_id: world_id.clone() },
            &message,
            due_at_ms,
            &subjects,
            now_ms,
            None,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule 1 failed: {err}"))),
        };
        let id2 = match log.schedule(
            AnnouncementSubject::World { world_id },
            &message,
            due_at_ms,
            &subjects,
            now_ms,
            None,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule 2 failed: {err}"))),
        };
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.lines().len(), 1);
    }

    #[test]
    fn prop_evaluate_respects_due_time_lateness_grace_and_retry_delivery(
        world_id in world_id_strategy(),
        message in message_strategy(),
        now_ms in 10_000u64..100_000u64,
        lead_ms in 10u64..50_000u64,
        lateness_ms in 0u64..180_000u64,
    ) {
        let mut published = BTreeSet::new();
        published.insert(world_id.clone());
        let subjects = WorldSet(published);

        let mut log = AnnouncementLog::new();
        let due_at_ms = now_ms.saturating_add(lead_ms);
        let id = match log.schedule(
            AnnouncementSubject::World { world_id },
            &message,
            due_at_ms,
            &subjects,
            now_ms,
            None,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule failed: {err}"))),
        };

        // Before due time, nothing fires.
        let early = match log.evaluate(due_at_ms.saturating_sub(1), &subjects, &mut NoDelivery, None) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("early evaluate failed: {err}"))),
        };
        prop_assert!(early.is_empty());
        if let Some(entry) = log.get(&id) {
            prop_assert_eq!(&entry.state, &AnnouncementState::Scheduled);
        } else {
            return Err(TestCaseError::fail("entry missing after schedule"));
        }

        // At or after due time with NoDelivery, fires with pending delivery and exact lateness.
        let fire_at_ms = due_at_ms.saturating_add(lateness_ms);
        let fired = match log.evaluate(fire_at_ms, &subjects, &mut NoDelivery, None) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("fire evaluate failed: {err}"))),
        };
        prop_assert_eq!(
            fired,
            vec![EvaluationOutcome::FiredDeliveryPending {
                id: id.clone(),
                late_by_ms: lateness_ms,
                reason: NO_DELIVERY_REASON.to_owned(),
            }]
        );
        if let Some(entry) = log.get(&id) {
            prop_assert_eq!(entry.state.is_late(), lateness_ms > ON_TIME_GRACE_MS);
            prop_assert_eq!(
                &entry.state,
                &AnnouncementState::Fired {
                    fired_at_ms: fire_at_ms,
                    late_by_ms: lateness_ms,
                    delivered_at_ms: None,
                }
            );
        } else {
            return Err(TestCaseError::fail("entry missing after fire"));
        }

        // Subsequent evaluation with accepting delivery channel delivers exactly once.
        let deliver_at_ms = fire_at_ms.saturating_add(500);
        let mut channel = RecordingDelivery::new();
        let delivered = match log.evaluate(deliver_at_ms, &subjects, &mut channel, None) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("deliver evaluate failed: {err}"))),
        };
        prop_assert_eq!(delivered, vec![EvaluationOutcome::Delivered { id: id.clone() }]);
        prop_assert_eq!(channel.accepted, vec![id.clone()]);

        // Third evaluation is a no-op.
        let repeat = match log.evaluate(deliver_at_ms.saturating_add(1_000), &subjects, &mut NoDelivery, None) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("repeat evaluate failed: {err}"))),
        };
        prop_assert!(repeat.is_empty());
    }

    #[test]
    fn prop_unpublishing_before_due_skips_and_cancel_prevents_firing(
        world_id in world_id_strategy(),
        msg_skip in message_strategy(),
        msg_cancel in message_strategy(),
        now_ms in 10_000u64..100_000u64,
        lead_ms in 10u64..50_000u64,
    ) {
        prop_assume!(msg_skip != msg_cancel);
        let mut published = BTreeSet::new();
        published.insert(world_id.clone());
        let subjects_live = WorldSet(published);
        let subjects_empty = WorldSet(BTreeSet::new());

        let mut log = AnnouncementLog::new();
        let due_at_ms = now_ms.saturating_add(lead_ms);

        let id_skip = match log.schedule(
            AnnouncementSubject::World { world_id: world_id.clone() },
            &msg_skip,
            due_at_ms,
            &subjects_live,
            now_ms,
            None,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule skip failed: {err}"))),
        };
        let id_cancel = match log.schedule(
            AnnouncementSubject::World { world_id },
            &msg_cancel,
            due_at_ms,
            &subjects_live,
            now_ms,
            None,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("schedule cancel failed: {err}"))),
        };

        // Cancel id_cancel before due time; second cancel is refused.
        if let Err(err) = log.cancel(&id_cancel, now_ms.saturating_add(1), None) {
            return Err(TestCaseError::fail(format!("cancel failed: {err}")));
        }
        let double_cancel = log.cancel(&id_cancel, now_ms.saturating_add(2), None);
        prop_assert!(matches!(double_cancel, Err(AnnouncementError::NotScheduled { .. })), "expected Err");

        // Evaluate after due time with subject unpublished: id_skip is skipped, id_cancel stays cancelled.
        let mut channel = RecordingDelivery::new();
        let outcomes = match log.evaluate(due_at_ms.saturating_add(10), &subjects_empty, &mut channel, None) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("evaluate failed: {err}"))),
        };
        prop_assert_eq!(outcomes, vec![EvaluationOutcome::Skipped { id: id_skip.clone() }]);
        prop_assert!(channel.accepted.is_empty());

        // Cancelling a skipped announcement is refused.
        let cancel_skipped = log.cancel(&id_skip, due_at_ms.saturating_add(20), None);
        prop_assert!(matches!(cancel_skipped, Err(AnnouncementError::NotScheduled { .. })), "expected Err");
    }
}
