//! Property-based tests for `creator_announcements`, `creator_index`, and
//! `creator_org_views` (`Refs #20785`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::creator_announcements::{
    Announcement, AnnouncementLog, AnnouncementState, AnnouncementSubject, AuthorWorlds,
    EvaluationOutcome, NoDelivery, ON_TIME_GRACE_MS,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexQuery,
    IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, ViewRequest, ViewUnavailable,
    check_schema_version,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn author_hex(seed: u8) -> String {
    encode_hex(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn minimal_journal(world_id: &str) -> Result<Vec<u8>, TestCaseError> {
    let entry = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    let mut buf = serde_json::to_vec(&entry)
        .map_err(|e| TestCaseError::fail(format!("serialize journal failed: {e}")))?;
    buf.push(b'\n');
    Ok(buf)
}

proptest! {
    #[test]
    fn announcement_id_is_deterministic_and_sensitive_to_due_time(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        message in "[A-Za-z0-9 .,!?-]{1,48}",
        due_a in 1_000_u64..10_000_000_u64,
        delta in 1_u64..50_000_u64,
    ) {
        let a1 = Announcement {
            subject: AnnouncementSubject::World { world_id: world_id.clone() },
            message: message.clone(),
            due_at_ms: due_a,
            scheduled_at_ms: 500,
        };
        let a2 = Announcement {
            subject: AnnouncementSubject::World { world_id },
            message,
            due_at_ms: due_a.saturating_add(delta),
            scheduled_at_ms: 500,
        };
        let id1 = a1.id().map_err(|e| TestCaseError::fail(format!("id1 failed: {e}")))?;
        let id1_repeat = a1.id().map_err(|e| TestCaseError::fail(format!("id1 repeat failed: {e}")))?;
        let id2 = a2.id().map_err(|e| TestCaseError::fail(format!("id2 failed: {e}")))?;
        prop_assert_eq!(id1.clone(), id1_repeat);
        prop_assert_ne!(id1, id2);
    }

    #[test]
    fn announcement_schedule_and_cancel_preserves_state_and_world_id(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        message in "[A-Za-z0-9 ]{1,32}",
        scheduled_at in 1_000_u64..1_000_000_u64,
        lead_ms in 1_000_u64..500_000_u64,
        cancel_offset in 1_u64..999_u64,
    ) {
        prop_assume!(!message.trim().is_empty());
        let mut worlds = AuthorWorlds::new();
        worlds
            .hold(&world_id, &Records::new())
            .map_err(|e| TestCaseError::fail(format!("hold failed: {e}")))?;

        let due_at = scheduled_at.saturating_add(lead_ms);
        let cancel_at = scheduled_at.saturating_add(cancel_offset);
        let mut log = AnnouncementLog::new();
        let id = log
            .schedule(
                AnnouncementSubject::World { world_id: world_id.clone() },
                &message,
                due_at,
                &worlds,
                scheduled_at,
                None,
            )
            .map_err(|e| TestCaseError::fail(format!("schedule failed: {e}")))?;

        prop_assert_eq!(log.len(), 1);
        prop_assert!(!log.is_empty());
        let entry = log
            .get(&id)
            .ok_or_else(|| TestCaseError::fail("scheduled entry missing"))?;
        prop_assert_eq!(&entry.state, &AnnouncementState::Scheduled);
        prop_assert_eq!(entry.announcement.subject.world_id(), world_id.as_str());

        log.cancel(&id, cancel_at, None)
            .map_err(|e| TestCaseError::fail(format!("cancel failed: {e}")))?;
        let cancelled = log
            .get(&id)
            .ok_or_else(|| TestCaseError::fail("cancelled entry missing"))?;
        let __pa = cancelled.state == AnnouncementState::Cancelled { at_ms: cancel_at };
        prop_assert!(__pa);
    }

    #[test]
    fn announcement_evaluate_no_delivery_marks_late_after_grace(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        due_at in 500_000_u64..5_000_000_u64,
        extra_late_ms in 1_u64..60_000_u64,
    ) {
        let mut worlds = AuthorWorlds::new();
        worlds
            .hold(&world_id, &Records::new())
            .map_err(|e| TestCaseError::fail(format!("hold failed: {e}")))?;

        let mut log = AnnouncementLog::new();
        let id = log
            .schedule(
                AnnouncementSubject::World { world_id },
                "Release update",
                due_at,
                &worlds,
                due_at.saturating_sub(10_000),
                None,
            )
            .map_err(|e| TestCaseError::fail(format!("schedule failed: {e}")))?;

        let mut delivery = NoDelivery;
        let eval_at = due_at
            .saturating_add(ON_TIME_GRACE_MS)
            .saturating_add(extra_late_ms);
        let outcomes = log
            .evaluate(eval_at, &worlds, &mut delivery, None)
            .map_err(|e| TestCaseError::fail(format!("evaluate failed: {e}")))?;
        prop_assert_eq!(outcomes.len(), 1);
        prop_assert!(matches!(
            outcomes[0],
            EvaluationOutcome::FiredDeliveryPending { .. }
        ), "expected FiredDeliveryPending");
        let entry = log
            .get(&id)
            .ok_or_else(|| TestCaseError::fail("evaluated entry missing"))?;
        prop_assert!(entry.state.is_late());
    }

    #[test]
    fn author_index_json_roundtrip_and_staleness_detection(
        seed in any::<u8>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        built_at in 1_000_u64..1_000_000_u64,
        bad_author in "[g-z]{1,12}",
    ) {
        prop_assert!(matches!(
            AuthorIndexBuilder::new(&bad_author, 0),
            Err(IndexError::Author)
        ));

        let author = author_hex(seed);
        let journal = minimal_journal(&world_id)?;
        let mut builder = AuthorIndexBuilder::new(&author, built_at)
            .map_err(|e| TestCaseError::fail(format!("builder failed: {e}")))?;
        builder
            .add_world(&world_id, journal.as_slice(), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("add_world failed: {e}")))?;
        let index = builder.finish();
        prop_assert_eq!(index.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
        prop_assert!(index.search(&IndexQuery::default()).is_empty());

        let mut current = BTreeMap::new();
        current.insert(world_id.clone(), journal.len() as u64);
        prop_assert!(index.staleness(&current).is_fresh());

        let json = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        let parsed = AuthorIndex::from_json(&json)
            .ok_or_else(|| TestCaseError::fail("from_json failed".to_owned()))?;
        prop_assert_eq!(&parsed, &index);

        let (loaded, status) =
            fresh_or_rebuild::<()>(Some(&json), &author, &current, || Ok(index.clone()))
                .map_err(|e| TestCaseError::fail(format!("fresh_or_rebuild failed: {e:?}")))?;
        prop_assert_eq!(status, IndexStatus::Fresh);
        prop_assert_eq!(loaded, index.clone());

        current.insert(format!("{world_id}-extra"), 32);
        let (_, stale_status) =
            fresh_or_rebuild::<()>(Some(&json), &author, &current, || Ok(index.clone()))
                .map_err(|e| TestCaseError::fail(format!("stale rebuild failed: {e:?}")))?;
        prop_assert!(matches!(
            stale_status,
            IndexStatus::Rebuilt(RebuildReason::Stale(_))
        ));

        let (_, missing_status) =
            fresh_or_rebuild::<()>(None, &author, &current, || Ok(index.clone()))
                .map_err(|e| TestCaseError::fail(format!("missing rebuild failed: {e:?}")))?;
        prop_assert_eq!(missing_status, IndexStatus::Rebuilt(RebuildReason::Missing));
    }

    #[test]
    fn organization_view_schema_json_and_text_render_consistently(
        seed in any::<u8>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        now_ms in 10_000_u64..1_000_000_u64,
    ) {
        let author = author_hex(seed);
        let journal = minimal_journal(&world_id)?;
        let mut builder = AuthorIndexBuilder::new(&author, now_ms.saturating_sub(500))
            .map_err(|e| TestCaseError::fail(format!("builder failed: {e}")))?;
        builder
            .add_world(&world_id, journal.as_slice(), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("add_world failed: {e}")))?;
        let index = builder.finish();

        let mut req = ViewRequest::new(now_ms);
        req.grouping = Grouping::State;
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.totals.worlds, 1);
        prop_assert_eq!(
            &view.announcements,
            &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
        );
        prop_assert!(view.announcements.value().is_none());
        prop_assert!(view.to_text().contains(&world_id));

        let json_str = view
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("view to_json failed: {e}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&json_str)
            .map_err(|e| TestCaseError::fail(format!("parse json failed: {e}")))?;
        prop_assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));
    }
}
