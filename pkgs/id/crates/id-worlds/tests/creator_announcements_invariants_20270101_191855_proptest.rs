#![forbid(unsafe_code)]
//! Property-based invariants for `id_worlds::creator_announcements` (Wave 208).
//!
//! Covers `Announcement::id` determinism and field sensitivity, schedule input
//! validation and idempotency, `AnnouncementLog::evaluate` due-time firing,
//! `ON_TIME_GRACE_MS` lateness boundary, `NoDelivery` retry -> delivered
//! transitions, unpublished subject skipping, and on-disk JSONL reload parity.

use std::collections::BTreeSet;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLine, AnnouncementLog,
    AnnouncementState, AnnouncementSubject, EvaluationOutcome, MAX_MESSAGE_BYTES,
    MAX_WORLD_ID_BYTES, NO_DELIVERY_REASON, NoDelivery, ON_TIME_GRACE_MS, PublishedSubjects,
};
use proptest::prelude::*;

#[derive(Clone, Debug, Default)]
struct MockPublished {
    worlds: BTreeSet<String>,
}

impl PublishedSubjects for MockPublished {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        match subject {
            AnnouncementSubject::World { world_id } => self.worlds.contains(world_id),
            AnnouncementSubject::Program { world_id, .. } => self.worlds.contains(world_id),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct AcceptDelivery {
    delivered: Vec<String>,
}

impl AnnouncementDelivery for AcceptDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.delivered.push(id.to_owned());
        Ok(())
    }
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,32}"
}

fn message_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9 .,!?_-]{0,120}"
}

proptest! {
    #[test]
    fn announcement_id_determinism_and_json_roundtrip(
        world_id in world_id_strategy(),
        message in message_strategy(),
        scheduled_at_ms in 1_700_000_000_000_u64..1_800_000_000_000_u64,
        delta_ms in 0_u64..10_000_000_u64,
    ) {
        let due_at_ms = scheduled_at_ms.saturating_add(delta_ms);
        let ann = Announcement {
            subject: AnnouncementSubject::World {
                world_id: world_id.clone(),
            },
            message: message.clone(),
            due_at_ms,
            scheduled_at_ms,
        };

        let id1 = ann.id();
        let id2 = ann.id();
        prop_assert!(id1.is_ok());
        prop_assert_eq!(&id1, &id2);
        if let Ok(id) = &id1 {
            prop_assert_eq!(id.len(), 64);
            prop_assert!(id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        }

        // Changing scheduled_at_ms changes the content address.
        let mut alt = ann.clone();
        alt.scheduled_at_ms = scheduled_at_ms.saturating_add(1);
        prop_assert_ne!(ann.id(), alt.id());

        // JSON round-trip and deny_unknown_fields.
        let encoded = serde_json::to_vec(&ann);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<Announcement, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(decoded.ok(), Some(ann));
        }
        let unknown: Result<AnnouncementLine, _> =
            serde_json::from_str(r#"{"sequence":1,"event":{"event":"cancelled","id":"aa","at_ms":1},"extra":true}"#);
        prop_assert!(unknown.is_err());
    }

    #[test]
    fn schedule_validation_and_idempotency(
        world_id in world_id_strategy(),
        message in message_strategy(),
        now_ms in 1_700_000_000_000_u64..1_800_000_000_000_u64,
        lead_ms in 1_u64..10_000_000_u64,
    ) {
        let due_at_ms = now_ms.saturating_add(lead_ms);
        let subject = AnnouncementSubject::World {
            world_id: world_id.clone(),
        };
        let mut subjects = MockPublished::default();
        let mut log = AnnouncementLog::new();

        // Unpublished subject fails cleanly without mutating the log.
        prop_assert!(matches!(
            log.schedule(subject.clone(), &message, due_at_ms, &subjects, now_ms, None),
            Err(AnnouncementError::NotPublished(_))
        ));
        prop_assert!(log.is_empty());

        subjects.worlds.insert(world_id);

        // Whitespace-only message, oversized message, oversized world_id, and past due_at_ms fail.
        prop_assert!(matches!(
            log.schedule(subject.clone(), "   \t\n ", due_at_ms, &subjects, now_ms, None),
            Err(AnnouncementError::Malformed(_))
        ));
        let too_long_msg = "a".repeat(MAX_MESSAGE_BYTES.saturating_add(1));
        prop_assert!(matches!(
            log.schedule(subject.clone(), &too_long_msg, due_at_ms, &subjects, now_ms, None),
            Err(AnnouncementError::Malformed(_))
        ));
        let too_long_world = AnnouncementSubject::World {
            world_id: "w".repeat(MAX_WORLD_ID_BYTES.saturating_add(1)),
        };
        prop_assert!(matches!(
            log.schedule(too_long_world, &message, due_at_ms, &subjects, now_ms, None),
            Err(AnnouncementError::Malformed(_))
        ));
        prop_assert!(matches!(
            log.schedule(subject.clone(), &message, now_ms.saturating_sub(1), &subjects, now_ms, None),
            Err(AnnouncementError::Malformed(_))
        ));
        prop_assert!(log.is_empty());

        // Valid schedule is idempotent for identical (subject, message, due_at_ms, now_ms).
        let id_first = log.schedule(subject.clone(), &message, due_at_ms, &subjects, now_ms, None);
        prop_assert!(id_first.is_ok());
        let id_second = log.schedule(subject, &message, due_at_ms, &subjects, now_ms, None);
        prop_assert_eq!(&id_first, &id_second);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.lines().len(), 1);
    }

    #[test]
    fn evaluate_firing_lateness_grace_and_delivery_retry(
        world_id in world_id_strategy(),
        message in message_strategy(),
        now_ms in 1_700_000_000_000_u64..1_800_000_000_000_u64,
        lead_ms in 10_u64..1_000_000_u64,
        late_by in 0_u64..=(ON_TIME_GRACE_MS.saturating_mul(2)),
    ) {
        let due_at_ms = now_ms.saturating_add(lead_ms);
        let subject = AnnouncementSubject::World {
            world_id: world_id.clone(),
        };
        let mut subjects = MockPublished::default();
        subjects.worlds.insert(world_id);

        let mut log = AnnouncementLog::new();
        let scheduled = log.schedule(subject, &message, due_at_ms, &subjects, now_ms, None);
        prop_assert!(scheduled.is_ok());
        let Ok(id) = scheduled else {
            return Ok(());
        };

        // Before due time: nothing fires.
        let mut no_delivery = NoDelivery;
        let early = log.evaluate(due_at_ms.saturating_sub(1), &subjects, &mut no_delivery, None);
        prop_assert_eq!(early, Ok(Vec::new()));

        // At due_at_ms + late_by: fires with delivery pending.
        let fire_at = due_at_ms.saturating_add(late_by);
        let fired = log.evaluate(fire_at, &subjects, &mut no_delivery, None);
        prop_assert_eq!(
            fired,
            Ok(vec![EvaluationOutcome::FiredDeliveryPending {
                id: id.clone(),
                late_by_ms: late_by,
                reason: NO_DELIVERY_REASON.to_owned(),
            }])
        );

        let entry = log.get(&id);
        prop_assert!(entry.is_some());
        if let Some(entry) = entry {
            prop_assert_eq!(entry.state.is_late(), late_by > ON_TIME_GRACE_MS);
            prop_assert_eq!(entry.state.name(), "fired, delivery pending");
        }

        // Retry with NoDelivery yields StillPending.
        let retry_pending = log.evaluate(fire_at.saturating_add(1), &subjects, &mut no_delivery, None);
        prop_assert_eq!(
            retry_pending,
            Ok(vec![EvaluationOutcome::StillPending {
                id: id.clone(),
                reason: NO_DELIVERY_REASON.to_owned(),
            }])
        );

        // Retry with accepting delivery marks Delivered.
        let deliver_at = fire_at.saturating_add(2);
        let mut accept = AcceptDelivery::default();
        let delivered = log.evaluate(deliver_at, &subjects, &mut accept, None);
        prop_assert_eq!(delivered, Ok(vec![EvaluationOutcome::Delivered { id: id.clone() }]));
        let expected_delivered = vec![id.clone()];
        prop_assert_eq!(&accept.delivered, &expected_delivered);
        if let Some(entry) = log.get(&id) {
            let expected_state = AnnouncementState::Fired {
                fired_at_ms: fire_at,
                late_by_ms: late_by,
                delivered_at_ms: Some(deliver_at),
            };
            prop_assert_eq!(&entry.state, &expected_state);
            prop_assert_eq!(entry.state.name(), "fired and delivered");
        }

        // Cancel after firing fails with NotScheduled; subsequent evaluate is a no-op.
        prop_assert!(matches!(
            log.cancel(&id, deliver_at.saturating_add(1), None),
            Err(AnnouncementError::NotScheduled { .. })
        ), "expected NotScheduled");
        prop_assert_eq!(
            log.evaluate(deliver_at.saturating_add(2), &subjects, &mut accept, None),
            Ok(Vec::new())
        );
    }

    #[test]
    fn evaluate_skips_unpublished_and_persists_roundtrip(
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        message in message_strategy(),
        now_ms in 1_700_000_000_000_u64..1_800_000_000_000_u64,
        lead_a in 10_u64..500_000_u64,
        lead_b in 500_001_u64..1_000_000_u64,
    ) {
        prop_assume!(world_a != world_b);
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        let Ok(dir) = dir else {
            return Ok(());
        };

        let mut subjects = MockPublished::default();
        subjects.worlds.insert(world_a.clone());
        subjects.worlds.insert(world_b.clone());

        let mut log = AnnouncementLog::new();
        let id_a = log.schedule(
            AnnouncementSubject::World { world_id: world_a.clone() },
            &message,
            now_ms.saturating_add(lead_a),
            &subjects,
            now_ms,
            Some(dir.path()),
        );
        let id_b = log.schedule(
            AnnouncementSubject::World { world_id: world_b },
            &message,
            now_ms.saturating_add(lead_b),
            &subjects,
            now_ms,
            Some(dir.path()),
        );
        prop_assert!(id_a.is_ok());
        prop_assert!(id_b.is_ok());
        let (Ok(id_a), Ok(id_b)) = (id_a, id_b) else {
            return Ok(());
        };

        // Unpublish world_a before due time, cancel world_b before due time.
        subjects.worlds.remove(&world_a);
        prop_assert_eq!(log.cancel(&id_b, now_ms.saturating_add(1), Some(dir.path())), Ok(()));

        let eval_at = now_ms.saturating_add(lead_b);
        let mut accept = AcceptDelivery::default();
        let outcomes = log.evaluate(eval_at, &subjects, &mut accept, Some(dir.path()));
        prop_assert_eq!(outcomes, Ok(vec![EvaluationOutcome::Skipped { id: id_a.clone() }]));
        prop_assert!(accept.delivered.is_empty());

        // entries() is ordered by (due_at_ms, id).
        let ordered = log.entries();
        prop_assert_eq!(ordered.len(), 2);
        prop_assert_eq!(&ordered[0].id, &id_a);
        prop_assert_eq!(&ordered[1].id, &id_b);

        // Reloading from disk reproduces identical AnnouncementLog.
        let reloaded = AnnouncementLog::load(dir.path());
        prop_assert_eq!(reloaded, Ok(log));
    }
}
