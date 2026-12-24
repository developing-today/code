//! Cross-module property-based tests for `creator_announcements`, `creator_growth`,
//! and `creator_org_views` (audit run `20261223-092105`, pick #1 `[405b136f7515]`).

use std::collections::BTreeSet;
use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementLog, AnnouncementState, AnnouncementSubject,
    EvaluationOutcome, MAX_MESSAGE_BYTES, NoDelivery, ON_TIME_GRACE_MS, PublishedSubjects,
};
use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, RETENTION_MIN_BUCKET,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexStatus, ProgramEntry, WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, ViewRequest,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use id_worlds::world::MAX_JOURNAL_VERSION;
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

#[derive(Debug)]
struct SetPublishedSubjects {
    worlds: BTreeSet<String>,
}

impl PublishedSubjects for SetPublishedSubjects {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        match subject {
            AnnouncementSubject::World { world_id } => self.worlds.contains(world_id),
            AnnouncementSubject::Program { world_id, .. } => self.worlds.contains(world_id),
        }
    }
}

#[derive(Debug)]
struct AlwaysAcceptDelivery {
    delivered: Vec<String>,
}

impl AnnouncementDelivery for AlwaysAcceptDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.delivered.push(id.to_owned());
        Ok(())
    }
}

fn author_hex(seed: u8) -> String {
    encode_hex(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn arb_grouping() -> impl Strategy<Value = Grouping> {
    prop_oneof![
        Just(Grouping::World),
        Just(Grouping::State),
        Just(Grouping::Tag),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `AnnouncementLog` schedule/evaluate/cancel invariants:
    /// - empty or over-limit messages fail closed,
    /// - `NoDelivery` moves due announcements to `Fired { delivered_at_ms: None }`,
    /// - a subsequent accepting delivery transitions them to `Delivered`,
    /// - `is_late()` matches `late_by_ms > ON_TIME_GRACE_MS`,
    /// - unpublished subjects at due time transition to `Skipped`.
    #[test]
    fn creator_announcements_schedule_evaluate_delivery_invariants(
        world_suffix in "[a-z]{1,8}",
        msg in "[a-zA-Z0-9 ]{1,40}".prop_filter("nonblank notice", |text| !text.trim().is_empty()),
        due_offset_ms in 1u64..100_000,
        eval_delay_ms in 0u64..200_000,
        stays_published in any::<bool>(),
    ) {
        let world_id = format!("w-{world_suffix}");
        let mut published = SetPublishedSubjects {
            worlds: BTreeSet::from([world_id.clone()]),
        };
        let mut log = AnnouncementLog::new();
        let t0 = 1_800_000_000_000u64;
        let due_at = t0.saturating_add(due_offset_ms);

        // A whitespace-only notice is empty under the scheduling contract.
        let blank = log.schedule(
            AnnouncementSubject::World { world_id: world_id.clone() },
            " ",
            due_at,
            &published,
            t0,
            None,
        );
        prop_assert!(matches!(blank, Err(id_worlds::creator_announcements::AnnouncementError::Malformed(_))));

        // Over-limit message must be refused.
        let oversized = "x".repeat(MAX_MESSAGE_BYTES.saturating_add(1));
        let over_res = log.schedule(
            AnnouncementSubject::World { world_id: world_id.clone() },
            &oversized,
            due_at,
            &published,
            t0,
            None,
        );
        prop_assert!(over_res.is_err());

        // Valid schedule succeeds.
        let id = log
            .schedule(
                AnnouncementSubject::World { world_id: world_id.clone() },
                &msg,
                due_at,
                &published,
                t0,
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("schedule failed: {err}")))?;

        if !stays_published {
            published.worlds.clear();
        }

        let eval_time = due_at.saturating_add(eval_delay_ms);
        let outcomes = log
            .evaluate(eval_time, &published, &mut NoDelivery, None)
            .map_err(|err| TestCaseError::fail(format!("evaluate failed: {err}")))?;
        prop_assert_eq!(outcomes.len(), 1);

        if !stays_published {
            prop_assert!(matches!(outcomes[0], EvaluationOutcome::Skipped { .. }), "assertion failed");
            let entry = log
                .get(&id)
                .ok_or_else(|| TestCaseError::fail("missing entry after skip"))?;
            prop_assert!(matches!(entry.state, AnnouncementState::Skipped { .. }), "assertion failed");
        } else {
            prop_assert!(matches!(
                outcomes[0],
                EvaluationOutcome::FiredDeliveryPending { .. }
            ), "assertion failed");
            let entry = log
                .get(&id)
                .ok_or_else(|| TestCaseError::fail("missing entry after pending"))?;
            prop_assert_eq!(entry.state.is_late(), eval_delay_ms > ON_TIME_GRACE_MS);

            // Second evaluation with an accepting channel completes delivery.
            let mut sink = AlwaysAcceptDelivery {
                delivered: Vec::new(),
            };
            let outcomes2 = log
                .evaluate(eval_time.saturating_add(1_000), &published, &mut sink, None)
                .map_err(|err| TestCaseError::fail(format!("second evaluate failed: {err}")))?;
            prop_assert_eq!(outcomes2.len(), 1);
            prop_assert!(matches!(outcomes2[0], EvaluationOutcome::Delivered { .. }), "assertion failed");
            prop_assert_eq!(sink.delivered, vec![id]);
        }
    }

    /// `GrowthBuilder` aggregates joins by UTC day, suppresses returning counts
    /// below `RETENTION_MIN_BUCKET`, tracks undated joins, and round-trips JSON.
    #[test]
    fn creator_growth_buckets_and_json_roundtrip(
        author_seed in 1u8..250,
        dated_count in 0u64..12,
        undated_count in 0u64..5,
    ) {
        let author = author_hex(author_seed);
        let built_at = 1_800_000_000_000u64;
        let mut builder = GrowthBuilder::new(&author, built_at)
            .map_err(|err| TestCaseError::fail(format!("GrowthBuilder::new failed: {err}")))?;

        let mut journal = String::new();
        journal.push_str(&format!(
            "{}\n",
            serde_json::json!({
                "entry": "created",
                "world_id": "quiz-hall",
                "version": MAX_JOURNAL_VERSION
            })
        ));
        let day_zero = 1_794_873_600_000u64;
        let mut next_id = 1u64;
        for i in 0..dated_count {
            journal.push_str(&format!(
                "{}\n",
                serde_json::json!({
                    "entry": "issued",
                    "participant": {"id": next_id, "display_name": format!("p-{i}")},
                    "digest": "cd".repeat(32),
                    "scopes": 1,
                    "issued_at": day_zero.saturating_add(i.saturating_mul(1000))
                })
            ));
            next_id = next_id.saturating_add(1);
        }
        for i in 0..undated_count {
            journal.push_str(&format!(
                "{}\n",
                serde_json::json!({
                    "entry": "issued",
                    "participant": {"id": next_id, "display_name": format!("u-{i}")},
                    "digest": "ab".repeat(32),
                    "scopes": 1
                })
            ));
            next_id = next_id.saturating_add(1);
        }

        builder
            .add_world("quiz-hall", Cursor::new(journal.as_bytes()))
            .map_err(|err| TestCaseError::fail(format!("add_world failed: {err}")))?;
        let growth = builder.finish();

        prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
        let wg = growth
            .world("quiz-hall")
            .ok_or_else(|| TestCaseError::fail("missing quiz-hall world growth"))?;
        prop_assert_eq!(wg.total_joins, dated_count.saturating_add(undated_count));
        prop_assert_eq!(wg.undated_joins, undated_count);
        for bucket in &wg.buckets {
            if bucket.joins < RETENTION_MIN_BUCKET {
                prop_assert_eq!(bucket.returning, BucketCount::BelowThreshold);
            }
        }

        let json = growth
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let parsed = AuthorGrowth::from_json(&json)
            .ok_or_else(|| TestCaseError::fail("AuthorGrowth::from_json returned None"))?;
        prop_assert_eq!(parsed, growth);
    }

    /// `OrganizationView::build` totals match index counts across all `Grouping`
    /// modes, emits valid schema-versioned JSON, and renders non-empty text.
    #[test]
    fn creator_org_views_totals_grouping_and_schema_roundtrip(
        author_seed in 1u8..250,
        grouping in arb_grouping(),
        draft_count in 0usize..4,
        pub_count in 0usize..4,
        include_schedule in any::<bool>(),
    ) {
        let author = author_hex(author_seed);
        let now_ms = 1_800_000_000_000u64;

        let mut programs = Vec::new();
        for i in 0..draft_count {
            let ver = u64::try_from(i).unwrap_or(0).saturating_add(1);
            programs.push(ProgramEntry {
                world_id: "world-alpha".to_owned(),
                program: ProgramIdentity {
                    author: author.clone(),
                    name: format!("draft-{i}"),
                    version: ver,
                    content_hash: format!("{:064x}", ver),
                },
                state: ProgramPublishState::Draft,
                description: None,
                tags: Vec::new(),
                installed: false,
                active: false,
            });
        }
        for i in 0..pub_count {
            let ver = u64::try_from(i).unwrap_or(0).saturating_add(10);
            programs.push(ProgramEntry {
                world_id: "world-alpha".to_owned(),
                program: ProgramIdentity {
                    author: author.clone(),
                    name: format!("pub-{i}"),
                    version: ver,
                    content_hash: format!("{:064x}", ver),
                },
                state: ProgramPublishState::Published,
                description: Some("published program".to_owned()),
                tags: vec!["arcade".to_owned()],
                installed: true,
                active: i == 0,
            });
        }

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: now_ms,
            worlds: vec![WorldEntry {
                world_id: "world-alpha".to_owned(),
                journal_bytes: 128,
                journal_entries: 4,
                journal_version: 12,
                torn_tail: false,
                installs: u64::try_from(pub_count).unwrap_or(0),
                active_module: (pub_count > 0).then(|| "pub-0".to_owned()),
                last_activity_ms: Some(now_ms),
            }],
            programs,
        };

        let log = AnnouncementLog::new();
        let mut req = ViewRequest::new(now_ms);
        req.grouping = grouping;
        let view = OrganizationView::build(
            &index,
            &IndexStatus::Fresh,
            include_schedule.then_some(&log),
            &req,
        );

        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.totals.worlds, 1);
        prop_assert_eq!(
            view.totals.programs,
            u64::try_from(draft_count.saturating_add(pub_count)).unwrap_or(0)
        );
        prop_assert_eq!(view.totals.drafts, u64::try_from(draft_count).unwrap_or(0));
        prop_assert_eq!(view.totals.published, u64::try_from(pub_count).unwrap_or(0));
        prop_assert_eq!(
            matches!(view.announcements, Section::Known(_)),
            include_schedule
        );

        let json_str = view
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("view.to_json failed: {err}")))?;
        let val: serde_json::Value = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(format!("json parse failed: {err}")))?;
        prop_assert_eq!(
            id_worlds::creator_org_views::check_schema_version(&val),
            Ok(ORG_VIEW_SCHEMA_VERSION)
        );
        prop_assert!(!view.to_text().is_empty());
    }
}
