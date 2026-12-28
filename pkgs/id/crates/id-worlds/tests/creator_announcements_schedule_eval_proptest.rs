//! Property-based tests for `creator_announcements` scheduling, evaluation, and cancellation.

use id_worlds::creator_announcements::{
    AnnouncementError, AnnouncementLog, AnnouncementState, AnnouncementSubject, AuthorWorlds,
    MAX_MESSAGE_BYTES, NoDelivery, ON_TIME_GRACE_MS,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn world_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,18}"
}

fn valid_message() -> impl Strategy<Value = String> {
    // Production rejects whitespace-only notice text (trimmed-empty check in
    // check_announcement), so guarantee a leading alphanumeric character.
    "[a-zA-Z0-9][a-zA-Z0-9 .,!?_-]{0,79}"
}

proptest! {
    #[test]
    fn schedule_is_idempotent_and_rejects_unpublished_or_invalid_inputs(
        held_world in world_slug(),
        unheld_world in world_slug(),
        message in valid_message(),
        now_ms in 1_000_u64..10_000_000,
        delta_ms in 0_u64..1_000_000,
        extra_bytes in 1_usize..32,
    ) {
        let mut worlds = AuthorWorlds::new();
        let hold_res = worlds.hold(&held_world, &Records::new());
        prop_assert!(hold_res.is_ok());

        let due_at = now_ms.saturating_add(delta_ms);
        let subject = AnnouncementSubject::World {
            world_id: held_world.clone(),
        };

        let mut log = AnnouncementLog::new();
        let first = log.schedule(subject.clone(), &message, due_at, &worlds, now_ms, None);
        prop_assert!(first.is_ok());
        if let Ok(id1) = first {
            let line_count = log.lines().len();
            let second = log.schedule(subject.clone(), &message, due_at, &worlds, now_ms, None);
            prop_assert_eq!(second, Ok(id1));
            prop_assert_eq!(log.lines().len(), line_count);
        }

        // Unheld world must be rejected as NotPublished.
        if unheld_world != held_world {
            let unpub = log.schedule(
                AnnouncementSubject::World {
                    world_id: unheld_world,
                },
                &message,
                due_at,
                &worlds,
                now_ms,
                None,
            );
            prop_assert!(matches!(unpub, Err(AnnouncementError::NotPublished(_))));
        }

        // Past due time must be rejected as Malformed.
        let past_due = now_ms.saturating_sub(1);
        let past_res = log.schedule(subject.clone(), &message, past_due, &worlds, now_ms, None);
        prop_assert!(matches!(past_res, Err(AnnouncementError::Malformed(_))));

        // Empty and oversized messages must be rejected as Malformed.
        let empty_res = log.schedule(subject.clone(), "", due_at, &worlds, now_ms, None);
        prop_assert!(matches!(empty_res, Err(AnnouncementError::Malformed(_))));

        let oversized = "x".repeat(MAX_MESSAGE_BYTES.saturating_add(extra_bytes));
        let over_res = log.schedule(subject, &oversized, due_at, &worlds, now_ms, None);
        prop_assert!(matches!(over_res, Err(AnnouncementError::Malformed(_))));
    }

    #[test]
    fn evaluate_fires_at_or_after_due_records_lateness_and_skips_released(
        world in world_slug(),
        message in valid_message(),
        now_ms in 1_000_u64..1_000_000,
        lead_ms in 10_u64..100_000,
        lag_ms in 0_u64..180_000,
        release_before_due in any::<bool>(),
    ) {
        let mut worlds = AuthorWorlds::new();
        prop_assert!(worlds.hold(&world, &Records::new()).is_ok());

        let due_at = now_ms.saturating_add(lead_ms);
        let subject = AnnouncementSubject::World {
            world_id: world.clone(),
        };

        let mut log = AnnouncementLog::new();
        let sched = log.schedule(subject, &message, due_at, &worlds, now_ms, None);
        prop_assert!(sched.is_ok());
        if let Ok(id) = sched {
            let mut delivery = NoDelivery;

            // Before due time: must remain Scheduled.
            let early = log.evaluate(due_at.saturating_sub(1), &worlds, &mut delivery, None);
            prop_assert!(early.is_ok());
            if let Some(entry) = log.get(&id) {
                prop_assert_eq!(entry.state.clone(), AnnouncementState::Scheduled);
            }

            if release_before_due {
                worlds.release(&world);
            }

            let eval_at = due_at.saturating_add(lag_ms);
            let due_eval = log.evaluate(eval_at, &worlds, &mut delivery, None);
            prop_assert!(due_eval.is_ok());

            if let Some(entry) = log.get(&id) {
                if release_before_due {
                    prop_assert!(matches!(entry.state, AnnouncementState::Skipped { .. }), "expected AnnouncementState::Skipped");
                } else {
                    prop_assert_eq!(
                        entry.state.clone(),
                        AnnouncementState::Fired {
                            fired_at_ms: eval_at,
                            late_by_ms: lag_ms,
                            delivered_at_ms: None,
                        }
                    );
                    prop_assert_eq!(entry.state.is_late(), lag_ms > ON_TIME_GRACE_MS);
                }
            }
        }
    }

    #[test]
    fn cancel_transitions_scheduled_once_and_refuses_double_cancel_or_unknown(
        world in world_slug(),
        message in valid_message(),
        now_ms in 1_000_u64..1_000_000,
        delta_ms in 10_u64..100_000,
        unknown_id in "[0-9a-f]{64}",
    ) {
        let mut worlds = AuthorWorlds::new();
        prop_assert!(worlds.hold(&world, &Records::new()).is_ok());

        let mut log = AnnouncementLog::new();
        let due_at = now_ms.saturating_add(delta_ms);
        let sched = log.schedule(
            AnnouncementSubject::World { world_id: world },
            &message,
            due_at,
            &worlds,
            now_ms,
            None,
        );
        prop_assert!(sched.is_ok());
        if let Ok(id) = sched {
            let cancel_at = now_ms.saturating_add(1);
            prop_assert_eq!(log.cancel(&id, cancel_at, None), Ok(()));
            if let Some(entry) = log.get(&id) {
                prop_assert_eq!(entry.state.clone(), AnnouncementState::Cancelled { at_ms: cancel_at });
            }

            // Second cancel must fail with NotScheduled.
            let second_cancel = log.cancel(&id, cancel_at.saturating_add(1), None);
            prop_assert!(matches!(second_cancel, Err(AnnouncementError::NotScheduled { .. })), "expected AnnouncementError::NotScheduled");

            if unknown_id != id {
                let unknown_res = log.cancel(&unknown_id, cancel_at, None);
                prop_assert_eq!(unknown_res, Err(AnnouncementError::Unknown(unknown_id)));
            }
        }
    }
}
