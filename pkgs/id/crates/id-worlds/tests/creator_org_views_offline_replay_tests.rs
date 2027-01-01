//! Defensive offline-replay, clock-skew, schedule-recovery, and schema-version
//! tests for `id_worlds::creator_org_views` (Refs #13745, Refs #6309, Refs #3447).
//!
//! All tests are strictly read-only over local in-memory fixtures and verify
//! deterministic replay semantics without external network or filesystem writes.

use anyhow::{Result, anyhow, ensure};
use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementLog, AnnouncementSubject, NoDelivery,
    PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexOrder, IndexQuery, IndexStatus, ProgramEntry,
    RebuildReason, Staleness, WorldEntry,
};
use id_worlds::creator_org_views::{
    DEFAULT_RECENT_LIMIT, Grouping, IndexSource, ORG_VIEW_SCHEMA_VERSION, OrganizationView,
    Section, Totals, UNTAGGED_GROUP, ViewRequest, ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;

const AUTHOR: &str = "aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44";
const T0: u64 = 1_800_000_000_000;
const MINUTE: u64 = 60_000;

struct AllPublished;

impl PublishedSubjects for AllPublished {
    fn is_published(&self, _subject: &AnnouncementSubject) -> bool {
        true
    }
}

struct CountingDelivery {
    delivered: u64,
}

impl AnnouncementDelivery for CountingDelivery {
    fn deliver(
        &mut self,
        _id: &str,
        _announcement: &Announcement,
    ) -> std::result::Result<(), String> {
        self.delivered = self.delivered.saturating_add(1);
        Ok(())
    }
}

fn make_world(
    id: &str,
    last_activity_ms: Option<u64>,
    installs: u64,
    torn_tail: bool,
) -> WorldEntry {
    WorldEntry {
        world_id: id.to_owned(),
        journal_bytes: 256,
        journal_entries: 8,
        journal_version: 14,
        torn_tail,
        installs,
        active_module: None,
        last_activity_ms,
    }
}

fn make_identity(name: &str, version: u64) -> ProgramIdentity {
    let salt = u64::try_from(name.len()).unwrap_or(0);
    ProgramIdentity {
        author: AUTHOR.to_owned(),
        name: name.to_owned(),
        version,
        content_hash: format!("{:064x}", version.saturating_mul(37).saturating_add(salt)),
    }
}

fn make_program(
    world_id: &str,
    name: &str,
    version: u64,
    state: ProgramPublishState,
    tags: &[&str],
    installed: bool,
    active: bool,
) -> ProgramEntry {
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: make_identity(name, version),
        state,
        description: Some(format!("{name} v{version} in {world_id}")),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        installed,
        active,
    }
}

fn sample_index() -> AuthorIndex {
    AuthorIndex {
        schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
        author: AUTHOR.to_owned(),
        built_at_ms: T0.saturating_sub(MINUTE),
        worlds: vec![
            make_world("gallery", None, 0, false),
            make_world("quiz-hall", Some(T0.saturating_sub(5 * MINUTE)), 2, true),
        ],
        programs: vec![
            make_program(
                "quiz-hall",
                "trivia",
                1,
                ProgramPublishState::Published,
                &["games", "trivia"],
                false,
                false,
            ),
            make_program(
                "quiz-hall",
                "trivia",
                2,
                ProgramPublishState::Draft,
                &["games", "trivia"],
                true,
                true,
            ),
            make_program(
                "gallery",
                "frames",
                1,
                ProgramPublishState::Published,
                &[],
                false,
                false,
            ),
        ],
    }
}

fn subject_world(world_id: &str) -> AnnouncementSubject {
    AnnouncementSubject::World {
        world_id: world_id.to_owned(),
    }
}

fn subject_program(world_id: &str, name: &str, version: u64) -> AnnouncementSubject {
    AnnouncementSubject::Program {
        world_id: world_id.to_owned(),
        program: make_identity(name, version),
    }
}

#[test]
fn schema_version_fail_closed_partition() -> Result<()> {
    ensure!(ORG_VIEW_SCHEMA_VERSION == 1);
    ensure!(DEFAULT_RECENT_LIMIT == 20);

    let ok_doc = serde_json::json!({
        "schema_version": 1,
        "future_optional_field": {"nested": true}
    });
    ensure!(check_schema_version(&ok_doc) == Ok(ORG_VIEW_SCHEMA_VERSION));

    // Any other integer major version must fail closed with Err(Some(v)).
    for other in [0_u64, 2, 99, u64::MAX] {
        let doc = serde_json::json!({ "schema_version": other });
        ensure!(check_schema_version(&doc) == Err(Some(other)));
    }

    // Missing, non-u64, or non-object payloads must fail closed with Err(None).
    for malformed in [
        serde_json::json!({}),
        serde_json::json!({ "schema_version": -1 }),
        serde_json::json!({ "schema_version": 1.0 }),
        serde_json::json!({ "schema_version": "1" }),
        serde_json::json!({ "schema_version": true }),
        serde_json::json!({ "schema_version": null }),
        serde_json::json!([]),
        serde_json::json!(1),
    ] {
        ensure!(check_schema_version(&malformed) == Err(None));
    }

    Ok(())
}

#[test]
fn clock_skew_and_offline_gap_boundary_between_upcoming_and_overdue() -> Result<()> {
    let mut log = AnnouncementLog::new();
    let pub_check = &AllPublished;
    let due_exact = T0 + 10 * MINUTE;
    let due_later = T0 + 20 * MINUTE;

    let _ = log
        .schedule(
            subject_world("gallery"),
            "exact-boundary",
            due_exact,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule exact failed: {err:?}"))?;
    let _ = log
        .schedule(
            subject_program("quiz-hall", "trivia", 1),
            "later-boundary",
            due_later,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule later failed: {err:?}"))?;

    let index = sample_index();

    // At due_at_ms == now_ms, the announcement is still classified as upcoming.
    let at_exact = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&log),
        &ViewRequest::new(due_exact),
    );
    let sched_exact = at_exact
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule at exact boundary"))?;
    ensure!(sched_exact.upcoming.len() == 2);
    ensure!(sched_exact.overdue.is_empty());

    // Advancing clock by 1 ms moves only the first entry to overdue; both remain pending.
    let one_ms_past = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&log),
        &ViewRequest::new(due_exact + 1),
    );
    let sched_past = one_ms_past
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule 1ms past"))?;
    ensure!(sched_past.upcoming.len() == 1);
    ensure!(sched_past.overdue.len() == 1);
    ensure!(sched_past.overdue[0].message == "exact-boundary");
    ensure!(sched_past.upcoming[0].message == "later-boundary");

    let gallery_row = one_ms_past
        .worlds
        .iter()
        .find(|w| w.world_id == "gallery")
        .ok_or_else(|| anyhow!("missing gallery world row"))?;
    let quiz_row = one_ms_past
        .worlds
        .iter()
        .find(|w| w.world_id == "quiz-hall")
        .ok_or_else(|| anyhow!("missing quiz-hall world row"))?;
    ensure!(gallery_row.pending_announcements == 1);
    ensure!(quiz_row.pending_announcements == 1);

    // Clock skew backward restores both entries to upcoming deterministically (read-only).
    let skewed_back = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&log),
        &ViewRequest::new(T0),
    );
    let sched_back = skewed_back
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule after clock skew back"))?;
    ensure!(sched_back.upcoming.len() == 2);
    ensure!(sched_back.overdue.is_empty());

    Ok(())
}

#[test]
fn offline_pause_late_firing_delivery_pending_and_recovery_replay() -> Result<()> {
    let mut log = AnnouncementLog::new();
    let pub_check = &AllPublished;

    let _ = log
        .schedule(
            subject_program("quiz-hall", "trivia", 1),
            "trivia-kickoff",
            T0 + MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule kickoff failed: {err:?}"))?;
    let _ = log
        .schedule(
            subject_world("gallery"),
            "gallery-open",
            T0 + 2 * MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule gallery failed: {err:?}"))?;

    // Node wakes up 60 minutes late while delivery channel is offline.
    let _ = log
        .evaluate(T0 + 61 * MINUTE, pub_check, &mut NoDelivery, None)
        .map_err(|err| anyhow!("evaluate offline failed: {err:?}"))?;

    let index = sample_index();
    let pending_view = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&log),
        &ViewRequest::new(T0 + 61 * MINUTE),
    );
    let pending_sched = pending_view
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule in delivery_pending phase"))?;
    ensure!(pending_sched.upcoming.is_empty());
    ensure!(pending_sched.overdue.is_empty());
    ensure!(pending_sched.delivery_pending.len() == 2);
    ensure!(
        pending_sched
            .delivery_pending
            .iter()
            .all(|row| row.state == "fired")
    );
    ensure!(pending_sched.delivery_pending.iter().all(|row| row.late));
    ensure!(pending_sched.fired_late == 2);

    // Once fired (even before delivery), pending_announcements on worlds/programs drops to 0.
    ensure!(
        pending_view
            .worlds
            .iter()
            .all(|w| w.pending_announcements == 0)
    );

    // Delivery channel comes back online and accepts both fired notices.
    let mut channel = CountingDelivery { delivered: 0 };
    let _ = log
        .evaluate(T0 + 62 * MINUTE, pub_check, &mut channel, None)
        .map_err(|err| anyhow!("evaluate recovery failed: {err:?}"))?;
    ensure!(channel.delivered == 2);

    let delivered_view = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&log),
        &ViewRequest::new(T0 + 62 * MINUTE),
    );
    let delivered_sched = delivered_view
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule after delivery"))?;
    ensure!(delivered_sched.delivery_pending.is_empty());
    ensure!(delivered_sched.recent.len() == 2);
    ensure!(
        delivered_sched
            .recent
            .iter()
            .all(|row| row.state == "delivered" && row.delivered_at_ms.is_some() && row.late)
    );
    ensure!(delivered_sched.fired_late == 2);

    Ok(())
}

#[test]
fn recent_finished_ordering_tiebreak_and_truncation_bounds() -> Result<()> {
    let mut log = AnnouncementLog::new();
    let pub_check = &AllPublished;

    let id_a = log
        .schedule(
            subject_world("gallery"),
            "cancel-early",
            T0 + 10 * MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule a failed: {err:?}"))?;
    let id_b = log
        .schedule(
            subject_world("gallery"),
            "cancel-tie-1",
            T0 + 11 * MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule b failed: {err:?}"))?;
    let id_c = log
        .schedule(
            subject_world("gallery"),
            "cancel-tie-2",
            T0 + 12 * MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule c failed: {err:?}"))?;

    log.cancel(&id_a, T0 + 100, None)
        .map_err(|err| anyhow!("cancel a failed: {err:?}"))?;
    log.cancel(&id_b, T0 + 500, None)
        .map_err(|err| anyhow!("cancel b failed: {err:?}"))?;
    log.cancel(&id_c, T0 + 500, None)
        .map_err(|err| anyhow!("cancel c failed: {err:?}"))?;

    let index = sample_index();
    let full_view = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&log),
        &ViewRequest::new(T0 + MINUTE),
    );
    let full_sched = full_view
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule"))?;
    ensure!(full_sched.recent.len() == 3);
    ensure!(full_sched.recent_omitted == 0);
    // Most recent cancellation timestamp comes first; equal timestamps tie-break by id ascending.
    ensure!(full_sched.recent[0].at_ms == Some(T0 + 500));
    ensure!(full_sched.recent[1].at_ms == Some(T0 + 500));
    ensure!(full_sched.recent[0].id <= full_sched.recent[1].id);
    ensure!(full_sched.recent[2].id == id_a);

    // Zero recent_limit omits all finished announcements without losing recent_omitted count.
    let mut zero_req = ViewRequest::new(T0 + MINUTE);
    zero_req.recent_limit = 0;
    let zero_view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &zero_req);
    let zero_sched = zero_view
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule for zero limit"))?;
    ensure!(zero_sched.recent.is_empty());
    ensure!(zero_sched.recent_omitted == 3);
    ensure!(
        zero_view
            .to_text()
            .contains("3 older finished announcement(s) not shown")
    );

    Ok(())
}

#[test]
fn unavailable_schedule_vs_empty_schedule_json_and_text_distinction() -> Result<()> {
    let index = sample_index();
    let unloaded =
        OrganizationView::build(&index, &IndexStatus::Fresh, None, &ViewRequest::new(T0));
    ensure!(unloaded.announcements == Section::Unavailable(ViewUnavailable::ScheduleNotLoaded));
    ensure!(unloaded.announcements.value().is_none());

    let unloaded_json: serde_json::Value = serde_json::from_str(&unloaded.to_json()?)?;
    ensure!(check_schema_version(&unloaded_json) == Ok(ORG_VIEW_SCHEMA_VERSION));
    ensure!(
        unloaded_json["announcements"]
            == serde_json::json!({"value": null, "reason": "schedule_not_loaded"})
    );
    ensure!(
        unloaded
            .to_text()
            .contains("unavailable: the announcement schedule was not loaded")
    );

    let empty_log = AnnouncementLog::new();
    let loaded_empty = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&empty_log),
        &ViewRequest::new(T0),
    );
    ensure!(loaded_empty.announcements.value().is_some());
    let empty_json: serde_json::Value = serde_json::from_str(&loaded_empty.to_json()?)?;
    ensure!(empty_json["announcements"].get("reason").is_none());
    ensure!(empty_json["announcements"]["value"]["upcoming"] == serde_json::json!([]));
    ensure!(loaded_empty.to_text().contains("Announcements\n  none\n"));

    Ok(())
}

#[test]
fn index_source_provenance_and_torn_tail_visibility() -> Result<()> {
    let index = sample_index();

    let stale_status = IndexStatus::Rebuilt(RebuildReason::Stale(Staleness {
        changed: vec!["quiz-hall".to_owned()],
        added: Vec::new(),
        removed: vec!["retired-world".to_owned()],
    }));
    let stale_view = OrganizationView::build(&index, &stale_status, None, &ViewRequest::new(T0));
    let stale_json: serde_json::Value = serde_json::from_str(&stale_view.to_json()?)?;
    ensure!(stale_json["index"]["source"]["status"] == "rebuilt");
    ensure!(stale_json["index"]["source"]["reason"] == "stale");
    ensure!(stale_json["index"]["source"]["changed"] == serde_json::json!(["quiz-hall"]));
    ensure!(stale_json["index"]["source"].get("added").is_none());
    ensure!(stale_json["index"]["source"]["removed"] == serde_json::json!(["retired-world"]));

    let stale_text = stale_view.to_text();
    ensure!(
        stale_text.contains("rebuilt (the stored index was stale: 1 changed, 0 added, 1 removed)")
    );
    ensure!(stale_text.contains("journal ends in a torn line"));

    for (reason, expected_reason) in [
        (RebuildReason::Missing, "missing"),
        (RebuildReason::Unreadable, "unreadable"),
        (RebuildReason::OtherAuthor, "other_author"),
    ] {
        let view = OrganizationView::build(
            &index,
            &IndexStatus::Rebuilt(reason),
            None,
            &ViewRequest::new(T0),
        );
        ensure!(matches!(view.index.source, IndexSource::Rebuilt { .. }));
        let json: serde_json::Value = serde_json::from_str(&view.to_json()?)?;
        ensure!(
            json["index"]["source"]
                == serde_json::json!({"status": "rebuilt", "reason": expected_reason})
        );
    }

    Ok(())
}

#[test]
fn world_filter_isolation_across_worlds_programs_and_schedule() -> Result<()> {
    let mut log = AnnouncementLog::new();
    let pub_check = &AllPublished;
    let _ = log
        .schedule(
            subject_world("gallery"),
            "gallery-notice",
            T0 + MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule gallery failed: {err:?}"))?;
    let _ = log
        .schedule(
            subject_program("quiz-hall", "trivia", 1),
            "quiz-notice",
            T0 + 2 * MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule quiz failed: {err:?}"))?;

    let index = sample_index();
    let mut gallery_req = ViewRequest::new(T0);
    gallery_req.query = IndexQuery {
        world_id: Some("gallery".to_owned()),
        ..IndexQuery::default()
    };
    let gallery_view =
        OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &gallery_req);
    ensure!(gallery_view.totals.worlds == 1);
    ensure!(gallery_view.totals.programs == 1);
    ensure!(gallery_view.worlds.len() == 1 && gallery_view.worlds[0].world_id == "gallery");
    let sched = gallery_view
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule"))?;
    ensure!(sched.upcoming.len() == 1);
    ensure!(sched.upcoming[0].subject.world_id == "gallery");

    // Filtering by a world absent from both index and schedule yields clean empty view.
    let mut missing_req = ViewRequest::new(T0);
    missing_req.query = IndexQuery {
        world_id: Some("nonexistent-world".to_owned()),
        ..IndexQuery::default()
    };
    let missing_view =
        OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &missing_req);
    ensure!(missing_view.totals == Totals::default());
    ensure!(missing_view.worlds.is_empty());
    ensure!(missing_view.groups.is_empty());
    let missing_sched = missing_view
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule for missing world"))?;
    ensure!(missing_sched.upcoming.is_empty());
    ensure!(missing_sched.overdue.is_empty());

    Ok(())
}

#[test]
fn grouping_modes_and_untagged_group_ordering_determinism() -> Result<()> {
    let index = sample_index();

    // State grouping puts "draft" before "published".
    let mut state_req = ViewRequest::new(T0);
    state_req.grouping = Grouping::State;
    state_req.query.order = IndexOrder::Name;
    let state_view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &state_req);
    let state_keys: Vec<&str> = state_view.groups.iter().map(|g| g.key.as_str()).collect();
    ensure!(state_keys == ["draft", "published"]);
    ensure!(state_view.totals.programs == 3);

    // Tag grouping puts UNTAGGED_GROUP strictly last without double-counting totals.
    let mut tag_req = ViewRequest::new(T0);
    tag_req.grouping = Grouping::Tag;
    let tag_view_a = OrganizationView::build(&index, &IndexStatus::Fresh, None, &tag_req);
    let tag_view_b = OrganizationView::build(&index, &IndexStatus::Fresh, None, &tag_req);
    let tag_keys: Vec<&str> = tag_view_a.groups.iter().map(|g| g.key.as_str()).collect();
    ensure!(tag_keys == ["games", "trivia", UNTAGGED_GROUP]);
    ensure!(tag_view_a.totals.programs == 3);
    ensure!(tag_view_a == tag_view_b);
    ensure!(tag_view_a.to_json()? == tag_view_b.to_json()?);
    ensure!(tag_view_a.to_text() == tag_view_b.to_text());

    Ok(())
}

#[test]
fn orphaned_world_announcement_and_short_author_edge_cases() -> Result<()> {
    let mut log = AnnouncementLog::new();
    let pub_check = &AllPublished;
    let _ = log
        .schedule(
            subject_world("deleted-world"),
            "orphan-notice",
            T0 + 5 * MINUTE,
            pub_check,
            T0,
            None,
        )
        .map_err(|err| anyhow!("schedule orphan failed: {err:?}"))?;

    // Short / non-ASCII author string must render safely without slicing panics.
    let mut index = sample_index();
    index.author = "αβγ".to_owned();

    let view = OrganizationView::build(
        &index,
        &IndexStatus::Fresh,
        Some(&log),
        &ViewRequest::new(T0),
    );
    let sched = view
        .announcements
        .value()
        .ok_or_else(|| anyhow!("expected loaded schedule"))?;
    ensure!(sched.upcoming.len() == 1);
    ensure!(sched.upcoming[0].subject.world_id == "deleted-world");
    // Worlds list contains only index.worlds, so sum of per-world pending is 0 while
    // the orphaned announcement remains visible in the schedule section.
    let world_pending_sum: u64 = view.worlds.iter().map(|w| w.pending_announcements).sum();
    ensure!(world_pending_sum == 0);

    let text = view.to_text();
    ensure!(text.starts_with("Organization view for author αβγ at "));

    Ok(())
}
