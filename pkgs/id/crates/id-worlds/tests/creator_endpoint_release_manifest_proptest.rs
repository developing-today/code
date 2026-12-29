//! Property-based integration tests for `id_worlds::creator_endpoint`
//! and `id_worlds::release_manifest` (`Refs #20785`).

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

fn hex_key(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn sample_world(
    world_id: String,
    joins_issued: u64,
    joins_revoked: u64,
    program_runs: u64,
    draft_programs: u64,
    published_programs: u64,
) -> WorldDashboard {
    WorldDashboard {
        world_id,
        journal_bytes: 128,
        journal_entries: 4,
        journal_version: JOURNAL_VERSION,
        torn_tail: false,
        joins_issued,
        joins_revoked,
        program_runs,
        active_module: None,
        draft_programs,
        published_programs,
        queue_open: 0,
        queue_closed: 0,
        last_activity_ms: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `creator_endpoint::serve` and `serve_world` enforce author-only v1 auth,
    /// reject non-Author roles and other authors, exclude opted-out worlds
    /// indistinguishably (`WorldNotServed`), and recompute totals strictly over
    /// served worlds.
    #[test]
    fn prop_creator_endpoint_auth_opt_out_and_totals(
        author_bytes in any::<[u8; 32]>(),
        other_bytes in any::<[u8; 32]>(),
        worlds_spec in prop::collection::vec(
            (arb_world_id(), 0u64..1000u64, 0u64..500u64, 0u64..200u64, any::<bool>()),
            1..=6,
        ),
        built_at_ms in 1_000u64..10_000_000u64,
    ) {
        prop_assume!(author_bytes != other_bytes);
        prop_assert_eq!(ENDPOINT_SCHEMA_VERSION, 1);
        prop_assert_eq!(OPT_OUT_SCHEMA_VERSION, 1);

        let author = hex_key(&author_bytes);
        let other = hex_key(&other_bytes);

        // Deduplicate world IDs deterministically.
        let mut seen = std::collections::BTreeSet::new();
        let mut worlds = Vec::new();
        let mut opt_out = match OptOutList::new(&author) {
            Ok(list) => list,
            Err(err) => return Err(TestCaseError::fail(format!("OptOutList::new failed: {err}"))),
        };

        for (wid, joins, revoked, runs, hide) in worlds_spec {
            if seen.insert(wid.clone()) {
                if hide {
                    opt_out.opt_out(&wid);
                }
                worlds.push(sample_world(wid, joins, revoked, runs, 1, 2));
            }
        }
        worlds.sort_by(|a, b| a.world_id.cmp(&b.world_id));

        let dashboard = AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms,
            worlds: worlds.clone(),
            queue: QueueCounts::default(),
            totals: DashboardTotals::default(),
        };

        // 1. Missing credentials or malformed hex -> Unauthenticated.
        prop_assert!(matches!(
            serve(&dashboard, None, &opt_out),
            Err(EndpointError::Unauthenticated)
        ));
        let bad_hex = CallerAuth {
            author: "not-hex".to_owned(),
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&bad_hex), &opt_out),
            Err(EndpointError::Unauthenticated)
        ));

        // 2. Non-Author roles -> WrongRole.
        for role in [EndpointRole::Moderator, EndpointRole::Visitor] {
            let wrong = CallerAuth {
                author: author.clone(),
                role,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&wrong), &opt_out),
                Err(EndpointError::WrongRole { role: got }) if got == role
            ), "expected EndpointError::WrongRole");
        }

        // 3. Different author -> NotAuthor.
        let other_caller = CallerAuth {
            author: other,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&other_caller), &opt_out),
            Err(EndpointError::NotAuthor)
        ));

        // 4. Authorized author sees only non-opted-out worlds with exact sums.
        let caller = CallerAuth {
            author: author.clone(),
            role: EndpointRole::Author,
        };
        let view = match serve(&dashboard, Some(&caller), &opt_out) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("serve failed: {err}"))),
        };
        let expected_ids = served_world_ids(&dashboard, &opt_out);
        let actual_ids: Vec<String> = view.worlds.iter().map(|w| w.world_id.clone()).collect();
        prop_assert_eq!(actual_ids, expected_ids);
        prop_assert_eq!(
            view.totals.worlds,
            u64::try_from(view.worlds.len()).unwrap_or(u64::MAX)
        );

        let expected_joins: u64 = view
            .worlds
            .iter()
            .fold(0u64, |acc, w| acc.saturating_add(w.joins_issued));
        prop_assert_eq!(view.totals.joins_issued, expected_joins);

        // Opted-out worlds and nonexistent worlds return identical WorldNotServed.
        for w in &worlds {
            let single = serve_world(&dashboard, Some(&caller), &opt_out, &w.world_id);
            if opt_out.is_opted_out(&w.world_id) {
                prop_assert!(matches!(single, Err(EndpointError::WorldNotServed)));
            } else {
                prop_assert_eq!(single.ok(), Some(w.clone()));
            }
        }
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&caller), &opt_out, "nonexistent-world-xyz"),
            Err(EndpointError::WorldNotServed)
        ));

        // 5. EndpointView and OptOutList JSON round-trips.
        let view_json = match view.to_json() {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("view.to_json failed: {err}"))),
        };
        prop_assert_eq!(EndpointView::from_json(&view_json), Some(view));

        let opt_json = match opt_out.to_json() {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("opt_out.to_json failed: {err}"))),
        };
        prop_assert_eq!(OptOutList::from_json(&opt_json), Some(opt_out));
    }

    /// `release_manifest` windows stay anchored to `JOURNAL_VERSION` and
    /// `MAX_JOURNAL_VERSION`, accept every in-window version, and refuse every
    /// out-of-window version with `JournalOutsideWindow`.
    #[test]
    fn prop_release_manifest_window_bounds_and_check(
        min_read in 1u32..50u32,
        span in 0u32..50u32,
        probe in 0u32..120u32,
    ) {
        let current = current_release_manifest();
        prop_assert_eq!(current, ReleaseManifest::current());
        prop_assert_eq!(current.journal_format.min_read, JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.max_write, MAX_JOURNAL_VERSION);

        let json = match current.to_json() {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("manifest to_json failed: {err}"))),
        };
        prop_assert!(json.contains("\"min_read\""));
        prop_assert!(json.contains("\"max_read\""));

        // Verify check_journal_version agrees with current window.
        let expected_ok = probe >= JOURNAL_VERSION && probe <= MAX_JOURNAL_VERSION;
        prop_assert_eq!(check_journal_version(probe).is_ok(), expected_ok);

        // Verify arbitrary JournalFormatWindow containment and refusal payload.
        let max_read = min_read.saturating_add(span);
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };
        let inside = probe >= min_read && probe <= max_read;
        prop_assert_eq!(window.contains(probe), inside);
        if inside {
            prop_assert_eq!(window.check(probe), Ok(()));
        } else {
            prop_assert_eq!(
                window.check(probe),
                Err(JournalOutsideWindow {
                    version: probe,
                    window,
                })
            );
        }
    }
}
