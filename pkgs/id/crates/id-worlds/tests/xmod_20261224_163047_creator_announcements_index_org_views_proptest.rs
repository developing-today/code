//! Cross-module property-based tests for `creator_announcements`, `creator_index`, and `creator_org_views`.
//!
//! Additive audit coverage for `developing-today/code` (`pkgs/id/crates/id-worlds`, Refs #20785).

#![allow(missing_docs)]

use std::collections::BTreeMap;
use std::io::Cursor;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementError, AnnouncementLog, AnnouncementState, AnnouncementSubject,
    AuthorWorlds, MAX_MESSAGE_BYTES, NoDelivery,
};
use id_worlds::creator_index::{
    AuthorIndex, AuthorIndexBuilder, IndexError, IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, ViewRequest, check_schema_version,
};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn valid_author_hex(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn created_journal(world_id: &str) -> Vec<u8> {
    let line = serde_json::json!({
        "entry": "created",
        "world_id": world_id,
        "version": MAX_JOURNAL_VERSION
    });
    format!("{line}\n").into_bytes()
}

proptest! {
    #[test]
    fn announcement_log_determinism_publish_gate_cancel_and_evaluate(
        world_suffix in "[a-z]{3,10}",
        message in "[a-zA-Z0-9 .,!?-]{1,64}",
        now_ms in 1_000_000_u64..=10_000_000_u64,
        due_offset_ms in 1_u64..=100_000_u64,
    ) {
        let world_id = format!("w-{world_suffix}");
        let due_at_ms = now_ms + due_offset_ms;
        let subject = AnnouncementSubject::World {
            world_id: world_id.clone(),
        };

        // Announcement::id is deterministic.
        let ann = Announcement {
            subject: subject.clone(),
            message: message.clone(),
            due_at_ms,
            scheduled_at_ms: now_ms,
        };
        let id1 = ann.id();
        let id2 = ann.id();
        prop_assert!(id1.is_ok());
        prop_assert_eq!(id1, id2);

        // Unpublished subject is refused.
        let empty_worlds = AuthorWorlds::new();
        let mut log = AnnouncementLog::new();
        // All-space notices fail validation before publication or delivery.
        let blank = " ".repeat(message.len());
        let rejected = log.schedule(
            subject.clone(),
            &blank,
            due_at_ms,
            &empty_worlds,
            now_ms,
            None,
        );
        prop_assert!(matches!(
            rejected,
            Err(AnnouncementError::Malformed(reason)) if reason == "the notice text is empty"
        ));
        prop_assert!(log.is_empty());
        prop_assert!(log.lines().is_empty());
        let message = if message.trim().is_empty() { "notice".to_owned() } else { message };

        prop_assert!(matches!(
            log.schedule(subject.clone(), &message, due_at_ms, &empty_worlds, now_ms, None),
            Err(AnnouncementError::NotPublished(_))
        ), "expected Err(AnnouncementError::NotPublished)");

        // Register world as published.
        let mut worlds = AuthorWorlds::new();
        let records = Records::default();
        prop_assert!(worlds.hold(&world_id, &records).is_ok());

        // Overlong message is refused.
        let too_long = "x".repeat(MAX_MESSAGE_BYTES + 1);
        prop_assert!(matches!(
            log.schedule(subject.clone(), &too_long, due_at_ms, &worlds, now_ms, None),
            Err(AnnouncementError::Malformed(_))
        ), "expected Err(AnnouncementError::Malformed)");

        // Valid schedule is idempotent on identical input.
        let Ok(id) = log.schedule(subject.clone(), &message, due_at_ms, &worlds, now_ms, None) else {
            return Err(TestCaseError::fail("published world announcement must schedule"));
        };
        let Ok(id_dup) = log.schedule(subject, &message, due_at_ms, &worlds, now_ms, None) else {
            return Err(TestCaseError::fail("duplicate schedule must be idempotent"));
        };
        prop_assert_eq!(&id, &id_dup);
        prop_assert_eq!(log.len(), 1);

        // Evaluating before due_at_ms leaves it Scheduled.
        let mut delivery = NoDelivery;
        let Ok(early_outcomes) = log.evaluate(now_ms, &worlds, &mut delivery, None) else {
            return Err(TestCaseError::fail("early evaluate must succeed"));
        };
        prop_assert!(early_outcomes.is_empty());
        prop_assert!(matches!(
            log.get(&id).map(|e| &e.state),
            Some(AnnouncementState::Scheduled)
        ), "expected Some");

        // Cancelling transitions to Cancelled; second cancel fails with NotScheduled.
        prop_assert!(log.cancel(&id, now_ms + 1, None).is_ok());
        prop_assert!(matches!(
            log.cancel(&id, now_ms + 2, None),
            Err(AnnouncementError::NotScheduled { .. })
        ), "expected Err(AnnouncementError::NotScheduled)");
    }

    #[test]
    fn author_index_staleness_fresh_or_rebuild_and_org_view_invariants(
        author_byte in any::<u8>(),
        built_at_ms in 1_000_u64..=10_000_000_u64,
        world_suffixes in prop::collection::btree_set("[a-z]{3,8}", 1..=4),
        grouping_idx in 0_usize..=2_usize,
    ) {
        let author = valid_author_hex(author_byte);
        let other_author = valid_author_hex(author_byte.wrapping_add(1));

        prop_assert!(matches!(
            AuthorIndexBuilder::new("bad-key", built_at_ms),
            Err(IndexError::Author)
        ), "expected Err(IndexError::Author)");

        let Ok(mut builder) = AuthorIndexBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author must construct AuthorIndexBuilder"));
        };
        let records = Records::default();
        let mut current_sizes = BTreeMap::new();
        for s in &world_suffixes {
            let wid = format!("w-{s}");
            let bytes = created_journal(&wid);
            current_sizes.insert(wid.clone(), bytes.len() as u64);
            prop_assert!(builder.add_world(&wid, Cursor::new(&bytes), &records).is_ok());
        }
        let index = builder.finish();
        prop_assert_eq!(index.worlds.len(), world_suffixes.len());

        // JSON round-trip is lossless.
        let Ok(json) = index.to_json() else {
            return Err(TestCaseError::fail("AuthorIndex::to_json must succeed"));
        };
        prop_assert_eq!(AuthorIndex::from_json(&json), Some(index.clone()));

        // Staleness is fresh when sizes match, stale when a world is added.
        prop_assert!(index.staleness(&current_sizes).is_fresh());
        let mut mutated = current_sizes.clone();
        mutated.insert("w-brand-new".to_owned(), 42);
        let stale = index.staleness(&mutated);
        prop_assert!(!stale.is_fresh());
        prop_assert!(stale.added.contains(&"w-brand-new".to_owned()));

        // fresh_or_rebuild returns Fresh for matching stored JSON, Rebuilt(OtherAuthor) for wrong author.
        let Ok((_, status_fresh)) = fresh_or_rebuild::<&str>(
            Some(&json),
            &author,
            &current_sizes,
            || Ok(index.clone()),
        ) else {
            return Err(TestCaseError::fail("fresh_or_rebuild must succeed"));
        };
        prop_assert_eq!(status_fresh, IndexStatus::Fresh);

        let Ok((_, status_other)) = fresh_or_rebuild::<&str>(
            Some(&json),
            &other_author,
            &current_sizes,
            || Ok(index.clone()),
        ) else {
            return Err(TestCaseError::fail("fresh_or_rebuild must succeed for other author"));
        };
        prop_assert_eq!(status_other, IndexStatus::Rebuilt(RebuildReason::OtherAuthor));

        // OrganizationView builds cleanly across all Grouping variants.
        let grouping = match grouping_idx {
            0 => Grouping::World,
            1 => Grouping::State,
            _ => Grouping::Tag,
        };
        let mut req = ViewRequest::new(built_at_ms);
        req.grouping = grouping;
        let log = AnnouncementLog::new();
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);
        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.totals.worlds, world_suffixes.len() as u64);
        prop_assert!(!view.to_text().is_empty());

        let Ok(view_json) = view.to_json() else {
            return Err(TestCaseError::fail("OrganizationView::to_json must succeed"));
        };
        let Ok(parsed_val) = serde_json::from_str::<serde_json::Value>(&view_json) else {
            return Err(TestCaseError::fail("OrganizationView JSON must parse"));
        };
        prop_assert_eq!(check_schema_version(&parsed_val), Ok(ORG_VIEW_SCHEMA_VERSION));
    }
}
