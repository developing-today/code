//! Property-based tests for `id_worlds::creator_announcements`.
//!
//! Covers `Announcement::id` determinism, `AuthorWorlds` scope gating,
//! schedule idempotency, due-time vs. late firing, `NoDelivery` retry
//! semantics, unpublish-triggered skipping, and cancel transition guards.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLog, AnnouncementState,
    AnnouncementSubject, AuthorWorlds, EvaluationOutcome, NoDelivery, ON_TIME_GRACE_MS,
};
use id_worlds::world::Records;
use proptest::prelude::*;

struct AcceptingDelivery {
    delivered_ids: Vec<String>,
}

impl AnnouncementDelivery for AcceptingDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.delivered_ids.push(id.to_owned());
        Ok(())
    }
}

fn world_subject(world_id: &str) -> AnnouncementSubject {
    AnnouncementSubject::World {
        world_id: world_id.to_owned(),
    }
}

proptest! {
    #[test]
    fn schedule_is_idempotent_and_rejects_unpublished_or_past_due(
        world_id in "[a-z][a-z0-9-]{1,12}",
        message in "[a-zA-Z0-9 ,.!]{1,64}",
        now_ms in 1_000u64..1_000_000,
        delta_ms in 0u64..100_000,
    ) {
        // schedule() validates the announcement before the published
        // check (check_announcement), so a blank message is Malformed,
        // never NotPublished — the sibling test below already assumes a
        // non-blank message; this one needs the same guard (latent:
        // minimal failing case was message = " ").
        prop_assume!(!message.trim().is_empty());
        let mut worlds = AuthorWorlds::new();
        let mut log = AnnouncementLog::new();
        let due_at_ms = now_ms.saturating_add(delta_ms);

        // Unpublished world -> NotPublished
        let err = log
            .schedule(world_subject(&world_id), &message, due_at_ms, &worlds, now_ms, None)
            .unwrap_err();
        prop_assert!(matches!(err, AnnouncementError::NotPublished(_)));
        prop_assert!(log.is_empty());

        // Host world
        worlds.hold(&world_id, &Records::new()).unwrap();

        // Due before now_ms -> Malformed
        let past_err = log
            .schedule(world_subject(&world_id), &message, now_ms - 1, &worlds, now_ms, None)
            .unwrap_err();
        prop_assert!(matches!(past_err, AnnouncementError::Malformed(_)));

        // Valid schedule + idempotent re-schedule
        let id1 = log
            .schedule(world_subject(&world_id), &message, due_at_ms, &worlds, now_ms, None)
            .unwrap();
        let id2 = log
            .schedule(world_subject(&world_id), &message, due_at_ms, &worlds, now_ms, None)
            .unwrap();
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.lines().len(), 1);
        prop_assert_eq!(log.get(&id1).map(|e| &e.state), Some(&AnnouncementState::Scheduled));
    }

    #[test]
    fn evaluate_never_fires_early_and_retries_pending_until_delivered(
        world_id in "[a-z][a-z0-9-]{1,12}",
        message in "[a-zA-Z0-9 ]{1,40}",
        sched_ms in 10_000u64..500_000,
        lead_ms in 1u64..50_000,
        lateness_ms in 0u64..200_000,
    ) {
        prop_assume!(!message.trim().is_empty());
        let mut worlds = AuthorWorlds::new();
        worlds.hold(&world_id, &Records::new()).unwrap();

        let due_ms = sched_ms.saturating_add(lead_ms);
        let mut log = AnnouncementLog::new();
        let id = log
            .schedule(world_subject(&world_id), &message, due_ms, &worlds, sched_ms, None)
            .unwrap();

        // Before due time: nothing fires
        let early = log.evaluate(due_ms - 1, &worlds, &mut NoDelivery, None).unwrap();
        prop_assert!(early.is_empty());
        prop_assert_eq!(log.get(&id).map(|e| &e.state), Some(&AnnouncementState::Scheduled));

        // At or after due time with NoDelivery -> FiredDeliveryPending
        let fire_ms = due_ms.saturating_add(lateness_ms);
        let out1 = log.evaluate(fire_ms, &worlds, &mut NoDelivery, None).unwrap();
        prop_assert_eq!(out1.len(), 1);
        prop_assert!(matches!(
            &out1[0],
            EvaluationOutcome::FiredDeliveryPending { id: oid, late_by_ms, .. }
            if oid == &id && *late_by_ms == lateness_ms
        ), "expected EvaluationOutcome::FiredDeliveryPending");
        let entry = log.get(&id).unwrap();
        prop_assert_eq!(entry.state.is_late(), lateness_ms > ON_TIME_GRACE_MS);

        // Second evaluation with NoDelivery -> StillPending
        let out2 = log
            .evaluate(fire_ms.saturating_add(10), &worlds, &mut NoDelivery, None)
            .unwrap();
        prop_assert_eq!(out2.len(), 1);
        prop_assert!(matches!(&out2[0], EvaluationOutcome::StillPending { id: oid, .. } if oid == &id), "expected EvaluationOutcome::StillPending");

        // Evaluation with AcceptingDelivery -> Delivered, then quiescent
        let mut delivery = AcceptingDelivery {
            delivered_ids: Vec::new(),
        };
        let out3 = log
            .evaluate(fire_ms.saturating_add(20), &worlds, &mut delivery, None)
            .unwrap();
        prop_assert_eq!(out3, vec![EvaluationOutcome::Delivered { id: id.clone() }]);
        prop_assert_eq!(&delivery.delivered_ids, &vec![id.clone()]);

        let out4 = log
            .evaluate(fire_ms.saturating_add(30), &worlds, &mut delivery, None)
            .unwrap();
        prop_assert!(out4.is_empty());
    }

    #[test]
    fn unreleased_world_skipped_when_due_and_cancel_blocks_firing(
        world_id in "[a-z][a-z0-9-]{1,12}",
        msg1 in "[a-z]{3,16}",
        msg2 in "[a-z]{3,16}",
        now_ms in 1_000u64..100_000,
    ) {
        prop_assume!(msg1 != msg2);
        let mut worlds = AuthorWorlds::new();
        worlds.hold(&world_id, &Records::new()).unwrap();

        let due_ms = now_ms + 500;
        let mut log = AnnouncementLog::new();
        let id_cancel = log
            .schedule(world_subject(&world_id), &msg1, due_ms, &worlds, now_ms, None)
            .unwrap();
        let id_skip = log
            .schedule(world_subject(&world_id), &msg2, due_ms, &worlds, now_ms, None)
            .unwrap();

        // Cancel first, and verify double-cancel fails with NotScheduled
        log.cancel(&id_cancel, now_ms + 10, None).unwrap();
        let err = log.cancel(&id_cancel, now_ms + 20, None).unwrap_err();
        prop_assert!(matches!(err, AnnouncementError::NotScheduled { .. }), "expected AnnouncementError::NotScheduled");

        // Release world before due time -> second announcement is Skipped
        worlds.release(&world_id);
        let mut delivery = AcceptingDelivery {
            delivered_ids: Vec::new(),
        };
        let outcomes = log.evaluate(due_ms + 100, &worlds, &mut delivery, None).unwrap();
        prop_assert_eq!(outcomes, vec![EvaluationOutcome::Skipped { id: id_skip.clone() }]);
        prop_assert!(delivery.delivered_ids.is_empty());
        prop_assert!(matches!(
            log.get(&id_skip).map(|e| &e.state),
            Some(AnnouncementState::Skipped { .. })
        ), "expected Some");
    }

    #[test]
    fn entries_sorted_by_due_time_then_id(
        due_offsets in prop::collection::vec(0u64..10_000, 1..16),
    ) {
        let mut worlds = AuthorWorlds::new();
        worlds.hold("world-a", &Records::new()).unwrap();
        let mut log = AnnouncementLog::new();
        let base = 50_000u64;
        for (i, off) in due_offsets.iter().enumerate() {
            let msg = format!("notice-{i}");
            log.schedule(world_subject("world-a"), &msg, base + off, &worlds, base, None)
                .unwrap();
        }
        let entries = log.entries();
        for pair in entries.windows(2) {
            let a = (pair[0].announcement.due_at_ms, &pair[0].id);
            let b = (pair[1].announcement.due_at_ms, &pair[1].id);
            prop_assert!(a <= b);
        }
    }
}
