#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLog, AnnouncementState,
    AnnouncementSubject, EvaluationOutcome, NoDelivery, ON_TIME_GRACE_MS, PublishedSubjects,
};

struct FixedSubjects(BTreeSet<String>);

impl PublishedSubjects for FixedSubjects {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        self.0.contains(subject.world_id())
    }
}

struct RecordingDelivery {
    delivered: Vec<String>,
}

impl AnnouncementDelivery for RecordingDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.delivered.push(id.to_owned());
        Ok(())
    }
}

#[test]
fn schedule_evaluate_and_deliver_announcement() {
    let subjects = FixedSubjects(BTreeSet::from(["world-1".to_owned()]));
    let mut log = AnnouncementLog::new();
    assert!(log.is_empty());

    let id = log
        .schedule(
            AnnouncementSubject::World {
                world_id: "world-1".to_owned(),
            },
            "Maintenance window starts soon",
            10_000,
            &subjects,
            5_000,
            None,
        )
        .unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log.get(&id).unwrap().state.name(), "scheduled");

    let mut delivery = RecordingDelivery {
        delivered: Vec::new(),
    };
    let outcomes = log
        .evaluate(
            10_000 + ON_TIME_GRACE_MS / 2,
            &subjects,
            &mut delivery,
            None,
        )
        .unwrap();
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        &outcomes[0],
        EvaluationOutcome::FiredAndDelivered { id: fired_id, .. } if fired_id == &id
    ));
    assert_eq!(delivery.delivered, vec![id.clone()]);
    assert!(!log.get(&id).unwrap().state.is_late());
}

#[test]
fn rejects_unpublished_and_supports_cancel_and_no_delivery() {
    let subjects = FixedSubjects(BTreeSet::from(["world-pub".to_owned()]));
    let mut log = AnnouncementLog::new();

    let err = log
        .schedule(
            AnnouncementSubject::World {
                world_id: "world-unpub".to_owned(),
            },
            "Should fail",
            20_000,
            &subjects,
            10_000,
            None,
        )
        .unwrap_err();
    assert!(matches!(err, AnnouncementError::NotPublished(_)));

    let id1 = log
        .schedule(
            AnnouncementSubject::World {
                world_id: "world-pub".to_owned(),
            },
            "Will cancel",
            20_000,
            &subjects,
            10_000,
            None,
        )
        .unwrap();
    log.cancel(&id1, 12_000, None).unwrap();
    assert!(matches!(
        log.get(&id1).unwrap().state,
        AnnouncementState::Cancelled { at_ms: 12_000 }
    ));

    let id2 = log
        .schedule(
            AnnouncementSubject::World {
                world_id: "world-pub".to_owned(),
            },
            "Pending delivery",
            25_000,
            &subjects,
            10_000,
            None,
        )
        .unwrap();
    let outcomes = log
        .evaluate(25_000, &subjects, &mut NoDelivery, None)
        .unwrap();
    assert!(outcomes.iter().any(|o| matches!(
        o,
        EvaluationOutcome::FiredDeliveryPending { id, .. } if id == &id2
    )));
}
