//! Property-based tests for [`id_worlds::creator_announcements`] announcement ID
//! determinism, grace-window lateness, bounds checks, and in-memory log lifecycle.
//!
//! Refs #20785.

use id_worlds::creator_announcements::{
    Announcement, AnnouncementError, AnnouncementLog, AnnouncementState, AnnouncementSubject,
    AuthorWorlds, MAX_MESSAGE_BYTES, MAX_WORLD_ID_BYTES, NoDelivery, ON_TIME_GRACE_MS,
};
use id_worlds::world::Records;
use proptest::prelude::*;

proptest! {
    #[test]
    fn announcement_id_is_deterministic_and_subject_extracts_world_id(
        world_id in "[a-z0-9_-]{1,32}",
        message in "[a-zA-Z0-9 .,-]{1,64}",
        due_at_ms in any::<u64>(),
        scheduled_at_ms in any::<u64>(),
    ) {
        let subject = AnnouncementSubject::World {
            world_id: world_id.clone(),
        };
        prop_assert_eq!(subject.world_id(), world_id.as_str());

        let ann = Announcement {
            subject,
            message,
            due_at_ms,
            scheduled_at_ms,
        };
        prop_assert_eq!(ann.id(), ann.id());
    }

    #[test]
    fn announcement_state_lateness_matches_on_time_grace_boundary(
        fired_at_ms in any::<u64>(),
        late_by_ms in 0u64..=(ON_TIME_GRACE_MS * 3),
        delivered_at_ms in prop::option::of(any::<u64>()),
    ) {
        prop_assert!(!AnnouncementState::Scheduled.is_late());
        prop_assert_eq!(AnnouncementState::Scheduled.name(), "scheduled");

        let cancelled = AnnouncementState::Cancelled { at_ms: fired_at_ms };
        prop_assert!(!cancelled.is_late());
        prop_assert_eq!(cancelled.name(), "cancelled");

        let skipped = AnnouncementState::Skipped {
            at_ms: fired_at_ms,
            reason: "unpublished".to_owned(),
        };
        prop_assert!(!skipped.is_late());
        prop_assert_eq!(skipped.name(), "skipped");

        let fired = AnnouncementState::Fired {
            fired_at_ms,
            late_by_ms,
            delivered_at_ms,
        };
        prop_assert_eq!(fired.is_late(), late_by_ms > ON_TIME_GRACE_MS);
        let expected_name = if delivered_at_ms.is_some() {
            "fired and delivered"
        } else {
            "fired, delivery pending"
        };
        prop_assert_eq!(fired.name(), expected_name);
    }

    #[test]
    fn announcement_log_enforces_bounds_idempotency_cancel_and_evaluation(
        world_id in "[a-z0-9_-]{1,24}",
        other_world in "[a-z0-9_-]{1,24}",
        message in "[a-zA-Z0-9 .,-]{1,64}",
        now_ms in 1_000u64..=1_000_000_000u64,
        lead_ms in 1u64..=100_000u64,
        extra_delay_ms in 0u64..=(ON_TIME_GRACE_MS * 2),
    ) {
        let mut worlds = AuthorWorlds::new();
        let records = Records::new();
        prop_assert!(worlds.hold(&world_id, &records).is_ok());

        let due_at_ms = now_ms + lead_ms;
        let mut log = AnnouncementLog::new();
        prop_assert!(log.is_empty());

        // Blank text is malformed before publication is considered. Keep
        // the rest of the lifecycle checks on a well-formed message.
        let blank = " ".repeat(message.len());
        prop_assert!(matches!(
            log.schedule(
                AnnouncementSubject::World { world_id: other_world.clone() },
                &blank,
                due_at_ms,
                &worlds,
                now_ms,
                None,
            ),
            Err(AnnouncementError::Malformed(reason)) if reason == "the notice text is empty"
        ), "expected Malformed for blank message");
        prop_assert!(log.is_empty());
        let message = if message.trim().is_empty() { "notice".to_owned() } else { message };

        // Oversized message rejected.
        let big_msg = "m".repeat(MAX_MESSAGE_BYTES + 1);
        prop_assert!(matches!(
            log.schedule(
                AnnouncementSubject::World {
                    world_id: world_id.clone(),
                },
                &big_msg,
                due_at_ms,
                &worlds,
                now_ms,
                None,
            ),
            Err(AnnouncementError::Malformed(_))
        ), "expected Malformed for oversized message");

        // Oversized world_id rejected.
        let big_world = "w".repeat(MAX_WORLD_ID_BYTES + 1);
        prop_assert!(matches!(
            log.schedule(
                AnnouncementSubject::World {
                    world_id: big_world,
                },
                &message,
                due_at_ms,
                &worlds,
                now_ms,
                None,
            ),
            Err(AnnouncementError::Malformed(_))
        ), "expected Malformed for oversized world_id");

        // Unheld world rejected with NotPublished.
        if other_world != world_id {
            prop_assert!(matches!(
                log.schedule(
                    AnnouncementSubject::World {
                        world_id: other_world,
                    },
                    &message,
                    due_at_ms,
                    &worlds,
                    now_ms,
                    None,
                ),
                Err(AnnouncementError::NotPublished(_))
            ), "expected NotPublished for unheld world");
        }

        // Valid schedule is idempotent.
        let subject = AnnouncementSubject::World {
            world_id: world_id.clone(),
        };
        let id1 = match log.schedule(subject.clone(), &message, due_at_ms, &worlds, now_ms, None) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "valid schedule failed: {err}");
                return Ok(());
            }
        };
        let id2 = match log.schedule(subject.clone(), &message, due_at_ms, &worlds, now_ms, None) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "idempotent schedule failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(log.len(), 1);

        // Evaluate at due_at_ms + extra_delay_ms with NoDelivery -> Fired (delivery pending).
        let eval_ms = due_at_ms + extra_delay_ms;
        let mut delivery = NoDelivery;
        prop_assert!(log.evaluate(eval_ms, &worlds, &mut delivery, None).is_ok());
        match log.get(&id1) {
            Some(entry) => {
                prop_assert_eq!(
                    &entry.state,
                    &AnnouncementState::Fired {
                        fired_at_ms: eval_ms,
                        late_by_ms: extra_delay_ms,
                        delivered_at_ms: None,
                    }
                );
                prop_assert_eq!(entry.state.is_late(), extra_delay_ms > ON_TIME_GRACE_MS);
            }
            None => prop_assert!(false, "scheduled entry missing after evaluate"),
        }

        // Cancelling a fired announcement is refused with NotScheduled.
        prop_assert!(matches!(
            log.cancel(&id1, eval_ms + 1, None),
            Err(AnnouncementError::NotScheduled { .. })
        ), "expected NotScheduled cancelling a fired announcement");

        // Fresh schedule -> cancel succeeds once, second cancel fails.
        let mut cancel_log = AnnouncementLog::new();
        let cid = match cancel_log.schedule(subject, &message, due_at_ms, &worlds, now_ms, None) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "fresh schedule for cancel failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(cancel_log.cancel(&cid, now_ms + 1, None).is_ok());
        prop_assert!(matches!(
            cancel_log.cancel(&cid, now_ms + 2, None),
            Err(AnnouncementError::NotScheduled { .. })
        ), "expected NotScheduled on second cancel");
    }
}
