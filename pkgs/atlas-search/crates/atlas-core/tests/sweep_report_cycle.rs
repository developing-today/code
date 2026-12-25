//! C8-I report/page ingestion cycle (developing-today/code#12304).
//!
//! One fixture-backed source cycle through the existing Atlas
//! ingestion seam, end to end: [`discover_reports`] reads a report
//! tree, [`run_once_with_staging`] lands the accepted report in a
//! registered staging unit and records it in the sweep state, and
//! [`embed_unit_into_shard`] promotes that unit into a core shard the
//! production fan-out reads. The test proves the three properties the
//! issue asks for:
//!
//! * the report is searchable after one successful cycle commits;
//! * replaying the same source revision stages nothing new;
//! * a failed parse or a failed staging batch leaves the sweep state
//!   (the source cursor: its landed content addresses and manifest)
//!   exactly as it was, so the next attempt retries the same source.

use std::path::{Path, PathBuf};

use atlas_core::aggregate::embed_unit_into_shard;
use atlas_core::embed::DocEmbedder;
use atlas_core::error::Result;
use atlas_core::filters::Filters;
use atlas_core::shards::scan::{FanoutQuery, fanout_scan};
use atlas_core::shards::{Tier, TierCeiling, open_from_spec};
use atlas_core::stage::{Registry, UnitState};
use atlas_core::sweep::{
    EnvelopeLine, Measurements, RunRequest, SourceClass, SweepState, load_state,
};
use atlas_core::sweep_adapters::{DiscoveredItem, discover_reports, run_once_with_staging};
use rusqlite::Connection;

const NOW: &str = "2026-12-04T00:00:00Z";
const UNIT: &str = "c8i-reports";

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-c8i-cycle-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

/// A document embedder keyed on content: the incident report lands
/// on the first axis, everything else on the second, so a
/// report-shaped query vector ranks the report first.
struct KeywordEmbedder;

impl DocEmbedder for KeywordEmbedder {
    fn embed_doc(&self, text: &str) -> Result<Vec<f32>> {
        if text.contains("postmortem") {
            Ok(vec![1.0, 0.0, 0.0])
        } else {
            Ok(vec![0.0, 1.0, 0.0])
        }
    }
}

fn request(run_id: &str, items: &[DiscoveredItem]) -> RunRequest {
    RunRequest {
        run_id: run_id.to_owned(),
        batch_id: format!("batch-{run_id}"),
        source_class: SourceClass::Reports,
        host: "fixture-host".to_owned(),
        at: NOW.to_owned(),
        now_unix: 1,
        candidates: items.iter().map(|item| item.facts.clone()).collect(),
        item_failures: Vec::new(),
        measurements: Measurements {
            src_free_bytes: 20 * 1024 * 1024 * 1024,
            src_volume_bytes: 20 * 1024 * 1024 * 1024,
            stg_free_bytes: 20 * 1024 * 1024 * 1024,
            ..Measurements::default()
        },
        envelope: Vec::<EnvelopeLine>::new(),
        embed_usd: 0.0,
        embedding_ledger_ref: Some(format!("ledger-{run_id}")),
        embedding_ledger: None,
        embed_usd_median: None,
    }
}

/// The parts of the sweep state that act as the source cursor.
fn cursor(state: &SweepState) -> (Vec<String>, usize) {
    (state.landed.iter().cloned().collect(), state.manifest.len())
}

fn staged_counts(conn: &Connection) -> (i64, i64) {
    conn.query_row(
        "SELECT (SELECT COUNT(*) FROM items WHERE unit_id = ?1), \
                (SELECT COUNT(*) FROM chunks_raw c JOIN items i ON i.id = c.item_id WHERE i.unit_id = ?1)",
        [UNIT],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .expect("staged counts")
}

fn search(shard_dir: &Path) -> Vec<(i64, f64)> {
    let set = open_from_spec(
        &format!("dir:{}", shard_dir.display()),
        TierCeiling(Tier::Internal),
        atlas_core::DEFAULT_VEC_TABLE,
    )
    .expect("open promoted shards");
    let filters = Filters::new(vec![], vec![], vec![], vec![], "personal", None, None).unwrap();
    fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &[1.0, 0.0, 0.0],
            shard_top_k: 10,
            global_top_k: 10,
            filters: &filters,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .expect("fan-out scan")
    .hits
    .into_iter()
    .map(|hit| (hit.chunk_id, hit.dist))
    .collect()
}

#[test]
fn a_report_is_searchable_after_one_cycle_and_failed_cycles_leave_the_cursor() {
    let dir = temp_dir("cycle");
    let tree = dir.join("reports");
    std::fs::create_dir_all(&tree).expect("report tree");
    let state_dir = dir.join("state");
    let shard_dir = dir.join("shards");

    let registry = Registry::open(&dir.join("registry.db")).expect("registry");
    let unit_db = dir.join("unit.db");
    registry
        .provision(&unit_db, UNIT, "fixture-reports", Tier::Internal, NOW)
        .expect("provision report unit");
    let conn = Connection::open(&unit_db).expect("open unit staging DB");

    // Failed parse: a report that is not UTF-8 stops discovery before
    // the sweep runs, so nothing is staged and no state is written.
    std::fs::write(tree.join("broken.md"), [0xff, 0xfe, 0x00]).expect("broken report");
    assert!(discover_reports(&tree, |_| Tier::Internal).is_err());
    assert_eq!(cursor(&load_state(&state_dir).unwrap()), (Vec::new(), 0));
    assert_eq!(staged_counts(&conn), (0, 0));
    std::fs::remove_file(tree.join("broken.md")).expect("drop broken report");

    // The source as the next attempt sees it: one finished postmortem
    // and one report still being written.
    let report_text = "Incident postmortem: the deploy queue stalled on a stale lock.";
    std::fs::write(tree.join("postmortem.md"), report_text).expect("final report");
    std::fs::write(tree.join("draft.md.tmp"), "half written").expect("partial report");
    let items = discover_reports(&tree, |_| Tier::Internal).expect("discover reports");
    assert_eq!(items.len(), 2);

    // Failed batch: the staging write fails mid-item. The item rolls
    // back and the sweep state does not record it as landed.
    conn.execute_batch(
        "CREATE TRIGGER fail_chunk BEFORE INSERT ON chunks_raw \
         BEGIN SELECT RAISE(ABORT, 'fixture staging failure'); END;",
    )
    .expect("failure trigger");
    assert!(
        run_once_with_staging(
            &state_dir,
            &request("run-fail", &items),
            &items,
            &conn,
            UNIT
        )
        .is_err()
    );
    assert_eq!(cursor(&load_state(&state_dir).unwrap()), (Vec::new(), 0));
    assert_eq!(staged_counts(&conn), (0, 0));
    conn.execute_batch("DROP TRIGGER fail_chunk")
        .expect("recover staging");

    // One successful cycle: the finished report lands once, the
    // partial one is held, and the cursor records the landed address.
    let first = run_once_with_staging(&state_dir, &request("run-1", &items), &items, &conn, UNIT)
        .expect("successful cycle");
    assert_eq!(first.report.as_ref().expect("run report").items_accepted, 1);
    assert!(
        first
            .records
            .iter()
            .any(|r| r.outcome == "held" && r.source_ref.ends_with("draft.md.tmp"))
    );
    let after_first = load_state(&state_dir).unwrap();
    let address = blake3::hash(report_text.as_bytes()).to_hex().to_string();
    assert_eq!(
        after_first.landed.iter().cloned().collect::<Vec<_>>(),
        vec![address]
    );
    let staged_after_first = staged_counts(&conn);
    assert_eq!(staged_after_first.0, 1);
    assert!(staged_after_first.1 >= 1);

    // Replay of the same source revision is idempotent: the report is
    // rejected as duplicate content and nothing new is staged.
    let replay = run_once_with_staging(&state_dir, &request("run-2", &items), &items, &conn, UNIT)
        .expect("replay cycle");
    assert_eq!(
        replay.report.as_ref().expect("run report").items_accepted,
        0
    );
    assert!(replay.records.iter().any(|r| {
        r.reason_code.as_deref() == Some("duplicate-content")
            && r.source_ref.ends_with("postmortem.md")
    }));
    assert_eq!(load_state(&state_dir).unwrap().landed, after_first.landed);
    assert_eq!(staged_counts(&conn), staged_after_first);
    drop(conn);

    // Commit: promotion embeds the unit into a core shard, and the
    // fan-out finds the report there.
    let promoted = embed_unit_into_shard(
        &registry,
        UNIT,
        &shard_dir,
        "reports",
        &KeywordEmbedder,
        NOW,
    )
    .expect("promote report unit");
    assert_eq!(promoted.items, 1);
    assert_eq!(
        registry.lookup(UNIT).unwrap().unwrap().state,
        UnitState::Merged
    );
    let hits = search(&shard_dir);
    assert!(!hits.is_empty(), "the committed report is searchable");
    let shard = Connection::open(&promoted.shard_path).expect("open promoted shard");
    let top_text: String = shard
        .query_row("SELECT text FROM chunks WHERE id = ?1", [hits[0].0], |r| {
            r.get(0)
        })
        .expect("top hit text");
    assert!(
        top_text.contains("postmortem"),
        "top hit is the report: {top_text:?}"
    );
    assert_eq!(
        hits.len(),
        promoted.chunks,
        "every committed report chunk is searchable"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
