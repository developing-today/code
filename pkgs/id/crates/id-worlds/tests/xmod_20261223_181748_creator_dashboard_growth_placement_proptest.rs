#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `creator_dashboard`, `creator_growth`,
//! and `creator_placement` (Refs #20785).
//!
//! Producer: Gemini | Timestamp: 2026-12-23T18:17:48-06:00 (2026-12-24T00:17:48Z)

use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder,
};
use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, RETENTION_MIN_BUCKET,
};
use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, ListingFacts, RECENCY_FRESH_DAYS,
    RECENCY_RECENT_DAYS, Recency, SignalKind, compute_signals, verify_served,
};
use id_worlds::program_bundle::{ProgramIdentity, ProgramSpec, export};
use id_worlds::program_publish_state::{ProgramPublishFact, record_fact};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn author_hex(seed: u8) -> String {
    let key = SigningKey::from_bytes(&[seed; 32]);
    encode_hex(&key.verifying_key().to_bytes())
}

fn created_line(world_id: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": MAX_JOURNAL_VERSION
        })
    )
}

fn issued_line(id: u64, name: &str, issued_at: Option<u64>) -> String {
    let mut obj = serde_json::json!({
        "entry": "issued",
        "participant": {"id": id, "display_name": name},
        "digest": "ab".repeat(32),
        "scopes": 1
    });
    if let Some(ts) = issued_at {
        obj["issued_at"] = serde_json::json!(ts);
    }
    format!("{obj}\n")
}

fn revoked_line(id: u64, revoked_at: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "revoked",
            "participant_id": id,
            "revoked_at": revoked_at
        })
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn dashboard_and_growth_agree_on_join_counts_and_torn_tail_from_same_journal(
        seed in 1_u8..=250,
        dated in prop::collection::vec((1_u64..=12, 0_u64..=4), 0..=18),
        undated_count in 0_usize..=5,
        revoked_count in 0_usize..=5,
        add_torn_tail in any::<bool>(),
    ) {
        let author = author_hex(seed);
        let base_day = 20_000_u64 * DAY_MS;
        let world_id = "world-shared-1";

        let mut journal = created_line(world_id);
        for (idx, (participant_id, day_offset)) in dated.iter().enumerate() {
            let ts = base_day + day_offset * DAY_MS + (idx as u64) * 1_000;
            journal.push_str(&issued_line(*participant_id, &format!("p-{idx}"), Some(ts)));
        }
        for idx in 0..undated_count {
            journal.push_str(&issued_line(100 + idx as u64, &format!("u-{idx}"), None));
        }
        for idx in 0..revoked_count {
            journal.push_str(&revoked_line(1 + idx as u64, base_day + 6 * DAY_MS + idx as u64));
        }
        if add_torn_tail {
            journal.push_str("{\"entry\":\"issued\",\"partial\":true");
        }

        let mut dash_builder = DashboardBuilder::new(&author, base_day + 10 * DAY_MS).unwrap();
        dash_builder
            .add_world(world_id, Cursor::new(journal.as_bytes()), &Records::default())
            .unwrap();
        let dash = dash_builder.finish(None);

        let mut growth_builder = GrowthBuilder::new(&author, base_day + 10 * DAY_MS).unwrap();
        growth_builder
            .add_world(world_id, Cursor::new(journal.as_bytes()))
            .unwrap();
        let growth = growth_builder.finish();

        prop_assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);

        let dw = dash.world(world_id).unwrap();
        let gw = growth.world(world_id).unwrap();
        prop_assert_eq!(dw.joins_issued, gw.total_joins);
        prop_assert_eq!(dw.joins_revoked, revoked_count as u64);
        prop_assert_eq!(dw.journal_entries, gw.journal_entries);
        prop_assert_eq!(dw.journal_bytes, gw.journal_bytes);
        prop_assert_eq!(dw.torn_tail, add_torn_tail);
        prop_assert_eq!(gw.torn_tail, add_torn_tail);

        let bucket_sum: u64 = gw.buckets.iter().map(|b| b.joins).sum();
        prop_assert_eq!(bucket_sum + gw.undated_joins, gw.total_joins);
        prop_assert_eq!(gw.undated_joins, undated_count as u64);

        // Both projections round-trip through JSON losslessly.
        let dash_json = dash.to_json().unwrap();
        let growth_json = growth.to_json().unwrap();
        prop_assert_eq!(AuthorDashboard::from_json(&dash_json).unwrap(), dash);
        prop_assert_eq!(AuthorGrowth::from_json(&growth_json).unwrap(), growth);
    }

    #[test]
    fn growth_retention_threshold_suppresses_small_counts_and_never_leaks_names(
        seed in 1_u8..=250,
        returning_count in 0_u64..=12,
        fresh_day1_count in 0_u64..=6,
    ) {
        let author = author_hex(seed);
        let day0 = 20_000_u64 * DAY_MS;
        let day1 = day0 + DAY_MS;
        let world_id = "world-retention";

        let mut journal = created_line(world_id);
        for id in 1..=returning_count {
            journal.push_str(&issued_line(id, &format!("secret-visitor-{id}"), Some(day0 + id * 100)));
        }
        // Ensure Day 0 exists even when returning_count == 0.
        if returning_count == 0 {
            journal.push_str(&issued_line(9_999, "secret-visitor-anchor", Some(day0 + 50)));
        }
        for id in 1..=returning_count {
            journal.push_str(&issued_line(id, &format!("secret-visitor-{id}"), Some(day1 + id * 100)));
        }
        for extra in 1..=fresh_day1_count {
            journal.push_str(&issued_line(
                1_000 + extra,
                &format!("secret-new-{extra}"),
                Some(day1 + 50_000 + extra),
            ));
        }

        let mut builder = GrowthBuilder::new(&author, day1 + DAY_MS).unwrap();
        builder
            .add_world(world_id, Cursor::new(journal.as_bytes()))
            .unwrap();
        let growth = builder.finish();
        let wg = growth.world(world_id).unwrap();

        prop_assert_eq!(wg.buckets[0].returning, BucketCount::BelowThreshold);
        if let Some(day1_bucket) = wg.buckets.get(1) {
            if returning_count < RETENTION_MIN_BUCKET {
                prop_assert_eq!(day1_bucket.returning, BucketCount::BelowThreshold);
            } else {
                prop_assert_eq!(day1_bucket.returning, BucketCount::Reported(returning_count));
            }
        }

        // No-surveillance check: participant display names never appear in JSON.
        let json = growth.to_json().unwrap();
        prop_assert!(!json.contains("secret-visitor-"));
        prop_assert!(!json.contains("secret-new-"));
    }

    #[test]
    fn dashboard_counts_only_own_author_publish_facts_and_totals_match_sum(
        seed_self in 1_u8..=120,
        seed_other in 121_u8..=240,
        world_counts in prop::collection::vec((0_u64..=3, 0_u64..=3), 1..=3),
    ) {
        let key_self = SigningKey::from_bytes(&[seed_self; 32]);
        let key_other = SigningKey::from_bytes(&[seed_other; 32]);
        let self_hex = encode_hex(&key_self.verifying_key().to_bytes());
        let mut builder = DashboardBuilder::new(&self_hex, 20_000 * DAY_MS).unwrap();

        let mut expected_draft = 0_u64;
        let mut expected_pub = 0_u64;

        for (w_idx, (n_draft, n_pub)) in world_counts.iter().enumerate() {
            let world_id = format!("world-{w_idx}");
            let journal = created_line(&world_id);
            let mut records = Records::default();

            for d in 0..*n_draft {
                let id = ProgramIdentity {
                    author: self_hex.clone(),
                    name: format!("draft-{w_idx}-{d}"),
                    version: d + 1,
                    content_hash: format!("{:064x}", (w_idx as u64) * 100 + d + 1),
                };
                record_fact(&mut records, &ProgramPublishFact::draft(id)).unwrap();
            }
            for p in 0..*n_pub {
                let bundle = export(
                    format!("pub-bytes-{w_idx}-{p}").into_bytes(),
                    ProgramSpec {
                        name: &format!("pub-{w_idx}-{p}"),
                        version: p + 1,
                        licence: None,
                        description: None,
                        categories: &[],
                        http_fetch_sources: &[],
                        level: None,
                    },
                    &key_self,
                )
                .unwrap();
                let fact = ProgramPublishFact::published(bundle.identity(), bundle.record()).unwrap();
                record_fact(&mut records, &fact).unwrap();
            }
            // Add a published fact from another author; it must be excluded.
            let other_bundle = export(
                format!("other-bytes-{w_idx}").into_bytes(),
                ProgramSpec {
                    name: &format!("other-{w_idx}"),
                    version: 1,
                    licence: None,
                    description: None,
                    categories: &[],
                    http_fetch_sources: &[],
                    level: None,
                },
                &key_other,
            )
            .unwrap();
            let other_fact = ProgramPublishFact::published(
                other_bundle.identity(),
                other_bundle.record(),
            )
            .unwrap();
            record_fact(&mut records, &other_fact).unwrap();

            builder
                .add_world(&world_id, Cursor::new(journal.as_bytes()), &records)
                .unwrap();
            expected_draft += *n_draft;
            expected_pub += *n_pub;
        }

        let dash = builder.finish(None);
        prop_assert_eq!(dash.totals.worlds, world_counts.len() as u64);
        prop_assert_eq!(dash.totals.draft_programs, expected_draft);
        prop_assert_eq!(dash.totals.published_programs, expected_pub);
        for (w_idx, (n_draft, n_pub)) in world_counts.iter().enumerate() {
            let row = dash.world(&format!("world-{w_idx}")).unwrap();
            prop_assert_eq!(row.draft_programs, *n_draft);
            prop_assert_eq!(row.published_programs, *n_pub);
        }
    }

    #[test]
    fn placement_signals_are_deterministic_review_independent_and_verify_served(
        seed in 1_u8..=250,
        now_days in 60_u64..=500,
        first_listed_age_days in 0_u64..=50,
        mut pub_offsets_days in prop::collection::vec(0_u64..=50, 0..=8),
        worlds in prop::collection::vec("[a-z]{3,8}", 0..=4),
        logged_subset_mask in any::<u8>(),
    ) {
        let now_ms = now_days * DAY_MS;
        let first_listed_at_ms = now_ms - first_listed_age_days * DAY_MS;
        pub_offsets_days.sort_unstable();
        let publication_times_ms: Vec<u64> = pub_offsets_days
            .iter()
            .rev()
            .map(|age| now_ms - age * DAY_MS)
            .collect();
        let transparency_worlds: Vec<String> = worlds
            .iter()
            .enumerate()
            .filter(|(i, _)| (logged_subset_mask >> (*i % 8)) & 1 == 1)
            .map(|(_, w)| w.clone())
            .collect();

        let identity = ProgramIdentity {
            author: author_hex(seed),
            name: "featured-demo".to_owned(),
            version: 1,
            content_hash: "ef".repeat(32),
        };
        let facts_clear = ListingFacts {
            identity,
            first_listed_at_ms,
            publication_times_ms,
            worlds,
            transparency_worlds,
            under_review: false,
        };
        let mut facts_review = facts_clear.clone();
        facts_review.under_review = true;

        // No coupling to v3 review state.
        let sig_clear = compute_signals(&facts_clear, now_ms);
        let sig_review = compute_signals(&facts_review, now_ms);
        prop_assert_eq!(sig_clear, sig_review);
        prop_assert!(verify_served(&sig_clear, &facts_clear, now_ms).is_ok());

        // Tampering with continuity reports SignalKind::Continuity.
        let mut tampered_c = sig_clear;
        tampered_c.continuity.continuous = !tampered_c.continuity.continuous;
        let disc = verify_served(&tampered_c, &facts_clear, now_ms).unwrap_err();
        prop_assert_eq!(disc.mismatched, vec![SignalKind::Continuity]);

        // Tampering with transparency reports SignalKind::Transparency.
        let mut tampered_t = sig_clear;
        tampered_t.transparency.complete = !tampered_t.transparency.complete;
        let disc_t = verify_served(&tampered_t, &facts_clear, now_ms).unwrap_err();
        prop_assert_eq!(disc_t.mismatched, vec![SignalKind::Transparency]);
    }

    #[test]
    fn placement_continuity_recency_and_transparency_boundary_invariants(
        seed in 1_u8..=250,
        now_days in 60_u64..=400,
        first_listed_age_days in 0_u64..=45,
        newest_age_days in prop::option::of(0_u64..=45),
        n_worlds in 0_usize..=4,
        n_logged in 0_usize..=4,
    ) {
        let now_ms = now_days * DAY_MS;
        let first_listed_at_ms = now_ms - first_listed_age_days * DAY_MS;
        let publication_times_ms = newest_age_days
            .map(|age| vec![now_ms - age * DAY_MS])
            .unwrap_or_default();
        let worlds: Vec<String> = (0..n_worlds).map(|i| format!("w-{i}")).collect();
        let logged_count = n_logged.min(n_worlds);
        let transparency_worlds: Vec<String> = worlds.iter().take(logged_count).cloned().collect();

        let facts = ListingFacts {
            identity: ProgramIdentity {
                author: author_hex(seed),
                name: "boundary-demo".to_owned(),
                version: 1,
                content_hash: "12".repeat(32),
            },
            first_listed_at_ms,
            publication_times_ms,
            worlds,
            transparency_worlds,
            under_review: false,
        };
        let sig = compute_signals(&facts, now_ms);

        prop_assert_eq!(sig.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            sig.continuity.listed_before_window,
            first_listed_age_days >= CONTINUITY_WINDOW_DAYS
        );
        prop_assert_eq!(
            sig.continuity.continuous,
            sig.continuity.listed_before_window
                && sig.continuity.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );

        match newest_age_days {
            None => {
                prop_assert_eq!(sig.update_recency.age_days, None);
                prop_assert_eq!(sig.update_recency.recency, Recency::Stale);
            }
            Some(age) => {
                prop_assert_eq!(sig.update_recency.age_days, Some(age));
                let expected = if age <= RECENCY_FRESH_DAYS {
                    Recency::Fresh
                } else if age <= RECENCY_RECENT_DAYS {
                    Recency::Recent
                } else {
                    Recency::Stale
                };
                prop_assert_eq!(sig.update_recency.recency, expected);
            }
        }

        prop_assert_eq!(sig.transparency.worlds, n_worlds as u64);
        prop_assert_eq!(sig.transparency.logged_worlds, logged_count as u64);
        prop_assert_eq!(sig.transparency.complete, logged_count == n_worlds);
    }
}
