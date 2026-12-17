#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::creator_announcements::{
    Announcement, AnnouncementLog, AnnouncementState, AnnouncementSubject, AuthorWorlds,
    EvaluationOutcome, NoDelivery, ON_TIME_GRACE_MS,
};
use id_worlds::world::Records;

#[test]
fn schedule_and_cancel_announcement_lifecycle() {
    let mut worlds = AuthorWorlds::new();
    worlds.hold("alpha-world", &Records::new()).unwrap();

    let mut log = AnnouncementLog::new();
    let subject = AnnouncementSubject::World {
        world_id: "alpha-world".to_owned(),
    };
    let id = log
        .schedule(
            subject.clone(),
            "Opening night!",
            2_000_000,
            &worlds,
            1_000_000,
            None,
        )
        .unwrap();
    assert_eq!(log.len(), 1);
    assert!(!log.is_empty());

    let entry = log.get(&id).unwrap();
    assert_eq!(entry.state, AnnouncementState::Scheduled);
    assert_eq!(entry.announcement.subject.world_id(), "alpha-world");

    log.cancel(&id, 1_500_000, None).unwrap();
    let cancelled = log.get(&id).unwrap();
    assert!(matches!(
        cancelled.state,
        AnnouncementState::Cancelled { at_ms: 1_500_000 }
    ));
}

#[test]
fn evaluate_with_no_delivery_keeps_entry_pending_and_records_lateness() {
    let mut worlds = AuthorWorlds::new();
    worlds.hold("beta-world", &Records::new()).unwrap();

    let mut log = AnnouncementLog::new();
    let subject = AnnouncementSubject::World {
        world_id: "beta-world".to_owned(),
    };
    let due_at = 1_000_000;
    let id = log
        .schedule(subject, "Patch notes live", due_at, &worlds, 900_000, None)
        .unwrap();

    let mut delivery = NoDelivery;
    let outcomes = log
        .evaluate(
            due_at + ON_TIME_GRACE_MS + 5_000,
            &worlds,
            &mut delivery,
            None,
        )
        .unwrap();
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        outcomes[0],
        EvaluationOutcome::FiredDeliveryPending { .. }
    ));
    let entry = log.get(&id).unwrap();
    assert!(entry.state.is_late());
}

#[test]
fn announcement_id_is_deterministic() {
    let a = Announcement {
        subject: AnnouncementSubject::World {
            world_id: "gamma".to_owned(),
        },
        message: "Hello".to_owned(),
        due_at_ms: 5000,
        scheduled_at_ms: 1000,
    };
    assert_eq!(a.id().unwrap(), a.id().unwrap());
}
