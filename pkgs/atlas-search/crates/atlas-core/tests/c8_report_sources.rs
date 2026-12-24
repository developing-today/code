//! C8-I forecast-source ingestion.
//!
//! Oracles: C4's `forecast-contract/v1` (`pm-stack/aggregator/src/forecast-contract.ts`)
//! and the C8 source-identity rule in #9576. One contract must retain a stable source
//! identity, a content-addressed revision, and Internal classification through the
//! existing Reports sweep; the normal sweep cursor is the replay/failure oracle.

use std::path::Path;

use atlas_core::aggregate::embed_unit_into_shard;
use atlas_core::c8_report_sources::discover_forecast_contracts;
use atlas_core::embed::DocEmbedder;
use atlas_core::error::Result;
use atlas_core::filters::Filters;
use atlas_core::shards::Tier;
use atlas_core::shards::scan::{FanoutQuery, fanout_scan};
use atlas_core::shards::{TierCeiling, open_from_spec};
use atlas_core::stage::{Registry, UnitState};
use atlas_core::sweep::{
    EnvelopeLine, Measurements, RunRequest, SourceClass, SweepState, load_state,
};
use atlas_core::sweep_adapters::{DiscoveredItem, run_once_with_staging};
use proptest::prelude::*;
use rusqlite::Connection;
use serde_json::{Value, json};

const NOW: &str = "2026-12-04T12:00:00Z";
const SOURCE_URL: &str = "https://pm.security.cab/api/forecasts.json";
const UNIT: &str = "c8i-forecast-contracts";

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-c8i-forecast-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

fn response(as_of: &str, status: &str) -> Value {
    json!({
        "contractVersion": "forecast-contract/v1",
        "generatedAt": NOW,
        "contracts": [{
            "contractVersion": "forecast-contract/v1",
            "type": "quota_exhaustion",
            "subjectRef": "quota:fixture",
            "scope": "quota pool fixture",
            "asOf": as_of,
            "modelVersion": "quota-wall/v1",
            "confidence": "unavailable",
            "reasons": [{"code": "quota_rate_unavailable", "text": "No measured rate"}],
            "limitations": [],
            "status": status,
            "poolId": "fixture",
            "provider": "fixture provider",
            "unit": "requests",
            "remainingAmount": 10,
            "limitAmount": 100,
            "nextReset": "2026-12-05T00:00:00Z",
            "inputWindow": {"from": null, "to": as_of},
            "inputCoverage": {"rateKnown": false, "missing": ["measured burn rate"]},
            "exhaustion": null
        }]
    })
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

struct ForecastEmbedder;

impl DocEmbedder for ForecastEmbedder {
    fn embed_doc(&self, text: &str) -> Result<Vec<f32>> {
        if text.contains("quota_exhaustion") {
            Ok(vec![1.0, 0.0, 0.0])
        } else {
            Ok(vec![0.0, 1.0, 0.0])
        }
    }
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
            // Above the live snapshot's 17 contracts, so the
            // every-chunk-is-searchable assertion is not capped by k.
            shard_top_k: 64,
            global_top_k: 64,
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
fn c4_forecast_contract_is_searchable_replayable_and_retry_safe() {
    let dir = temp_dir("cycle");
    let state_dir = dir.join("state");
    let shard_dir = dir.join("shards");
    let registry = Registry::open(&dir.join("registry.db")).expect("registry");
    let unit_db = dir.join("unit.db");
    registry
        .provision(&unit_db, UNIT, "c4-forecast-source", Tier::Internal, NOW)
        .expect("provision forecast unit");
    let conn = Connection::open(&unit_db).expect("open unit staging DB");
    let body = response(NOW, "quota_rate_unavailable").to_string();
    let items = discover_forecast_contracts(&body, SOURCE_URL).expect("discover C4 forecast");

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].sensitivity, Tier::Internal);
    assert_eq!(
        items[0].facts.source_ref,
        "forecast-contract/v1:quota_exhaustion:quota:fixture"
    );
    assert!(items[0].facts.content_address.is_some());
    assert!(items[0].text.contains("forecast-contract/v1"));
    assert!(items[0].text.contains("quota_rate_unavailable"));

    // Failed staging is retryable: no cursor advances and no partial item lands.
    conn.execute_batch(
        "CREATE TRIGGER fail_chunk BEFORE INSERT ON chunks_raw \
         BEGIN SELECT RAISE(ABORT, 'fixture staging failure'); END;",
    )
    .expect("install failure trigger");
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
        .expect("remove failure trigger");

    let first = run_once_with_staging(&state_dir, &request("run-1", &items), &items, &conn, UNIT)
        .expect("successful cycle");
    assert_eq!(first.report.as_ref().unwrap().items_accepted, 1);
    let after_first = load_state(&state_dir).unwrap();
    let staged_after_first = staged_counts(&conn);
    assert_eq!(staged_after_first.0, 1);
    assert!(staged_after_first.1 >= 1);

    let replay = run_once_with_staging(&state_dir, &request("run-2", &items), &items, &conn, UNIT)
        .expect("idempotent replay");
    assert_eq!(replay.report.as_ref().unwrap().items_accepted, 0);
    assert!(replay.records.iter().any(|record| {
        record.reason_code.as_deref() == Some("duplicate-content")
            && record.source_ref == items[0].facts.source_ref
    }));
    assert_eq!(load_state(&state_dir).unwrap().landed, after_first.landed);
    assert_eq!(staged_counts(&conn), staged_after_first);
    drop(conn);

    let promoted = embed_unit_into_shard(
        &registry,
        UNIT,
        &shard_dir,
        "c4-forecasts",
        &ForecastEmbedder,
        NOW,
    )
    .expect("promote forecast source");
    assert_eq!(promoted.items, 1);
    assert_eq!(
        registry.lookup(UNIT).unwrap().unwrap().state,
        UnitState::Merged
    );
    let hits = search(&shard_dir);
    assert!(
        !hits.is_empty(),
        "the C4 forecast is searchable after one cycle"
    );
    let shard = Connection::open(&promoted.shard_path).expect("open promoted shard");
    let top_text: String = shard
        .query_row(
            "SELECT text FROM chunks WHERE id = ?1",
            [hits[0].0],
            |row| row.get(0),
        )
        .expect("top result text");
    assert!(
        top_text.contains("quota_exhaustion"),
        "quota query ranks forecast first: {top_text:?}"
    );
    assert_eq!(hits.len(), promoted.chunks);

    let _ = std::fs::remove_dir_all(&dir);
}

proptest! {
    #[test]
    fn forecast_identity_is_stable_and_revision_changes_track_source_content(
        status in "[a-z]{3,18}"
    ) {
        let first = discover_forecast_contracts(
            &response("2026-12-04T12:00:00Z", "quota_rate_unavailable").to_string(),
            SOURCE_URL,
        ).unwrap();
        let second_status = format!("changed-{status}");
        let second = discover_forecast_contracts(
            &response("2026-12-04T12:01:00Z", &second_status).to_string(),
            SOURCE_URL,
        ).unwrap();

        prop_assert_eq!(first.len(), 1);
        prop_assert_eq!(second.len(), 1);
        prop_assert_eq!(&first[0].facts.source_ref, &second[0].facts.source_ref);
        prop_assert_ne!(&first[0].facts.content_address, &second[0].facts.content_address);
    }
}

/// Live-input snapshot of the C4 source, captured 2026-12-08T17:09:01Z from
/// the laptop aggregator (`GET /api/forecasts.json`, 17 contracts, all
/// `quota_exhaustion`). Live operational quota amounts are redacted to the
/// neutral fixture values (remaining 10 / limit 100); live identity fields
/// (`type`/`subjectRef`/`asOf`/`scope`/`modelVersion`), shape, and order are
/// verbatim. Refresh this fixture from the live source when the contract
/// count or types change; see #19596 slice 3.
const LIVE_FIXTURE: &str = include_str!("fixtures/c8i-forecasts-live-2026-12-08.json");

#[test]
fn live_forecast_snapshot_is_searchable_replayable_and_retry_safe() {
    let dir = temp_dir("live-cycle");
    let state_dir = dir.join("state");
    let shard_dir = dir.join("shards");
    let registry = Registry::open(&dir.join("registry.db")).expect("registry");
    let unit_db = dir.join("unit.db");
    registry
        .provision(&unit_db, UNIT, "c4-forecast-source", Tier::Internal, NOW)
        .expect("provision forecast unit");
    let conn = Connection::open(&unit_db).expect("open unit staging DB");
    let items = discover_forecast_contracts(LIVE_FIXTURE, SOURCE_URL).expect("discover live C4");
    let rediscovered =
        discover_forecast_contracts(LIVE_FIXTURE, SOURCE_URL).expect("rediscover live C4");

    // All 17 live contracts convert, each with a stable identity and a
    // content-addressed revision; discovery itself is deterministic.
    assert_eq!(items.len(), 17);
    assert_eq!(rediscovered.len(), 17);
    let mut refs: Vec<&str> = items.iter().map(|i| i.facts.source_ref.as_str()).collect();
    refs.sort_unstable();
    refs.dedup();
    assert_eq!(refs.len(), 17, "live source identities are distinct");
    for (item, again) in items.iter().zip(rediscovered.iter()) {
        assert_eq!(item.facts.source_ref, again.facts.source_ref);
        assert_eq!(item.facts.content_address, again.facts.content_address);
        assert_eq!(item.sensitivity, Tier::Internal);
        assert!(item.facts.content_address.is_some());
        assert!(item.text.contains("quota_exhaustion"));
    }
    assert!(
        items
            .iter()
            .any(|i| i.facts.source_ref.ends_with("quota:meta")),
        "live snapshot carries the quota:meta contract"
    );

    // Failed staging is retryable: no cursor advances and no partial item lands.
    conn.execute_batch(
        "CREATE TRIGGER fail_chunk BEFORE INSERT ON chunks_raw \
         BEGIN SELECT RAISE(ABORT, 'fixture staging failure'); END;",
    )
    .expect("install failure trigger");
    assert!(
        run_once_with_staging(
            &state_dir,
            &request("live-run-fail", &items),
            &items,
            &conn,
            UNIT
        )
        .is_err()
    );
    assert_eq!(cursor(&load_state(&state_dir).unwrap()), (Vec::new(), 0));
    assert_eq!(staged_counts(&conn), (0, 0));
    conn.execute_batch("DROP TRIGGER fail_chunk")
        .expect("remove failure trigger");

    let first = run_once_with_staging(
        &state_dir,
        &request("live-run-1", &items),
        &items,
        &conn,
        UNIT,
    )
    .expect("successful live cycle");
    assert_eq!(first.report.as_ref().unwrap().items_accepted, 17);
    let after_first = load_state(&state_dir).unwrap();
    let staged_after_first = staged_counts(&conn);
    assert_eq!(staged_after_first.0, 17);
    assert!(staged_after_first.1 >= 17);

    let replay = run_once_with_staging(
        &state_dir,
        &request("live-run-2", &items),
        &items,
        &conn,
        UNIT,
    )
    .expect("idempotent live replay");
    assert_eq!(replay.report.as_ref().unwrap().items_accepted, 0);
    assert!(
        replay
            .records
            .iter()
            .filter(|record| { record.reason_code.as_deref() == Some("duplicate-content") })
            .count()
            == 17,
        "every live contract replays as duplicate-content"
    );
    assert_eq!(load_state(&state_dir).unwrap().landed, after_first.landed);
    assert_eq!(staged_counts(&conn), staged_after_first);
    drop(conn);

    let promoted = embed_unit_into_shard(
        &registry,
        UNIT,
        &shard_dir,
        "c4-forecasts",
        &ForecastEmbedder,
        NOW,
    )
    .expect("promote live forecast source");
    assert_eq!(promoted.items, 17);
    assert_eq!(
        registry.lookup(UNIT).unwrap().unwrap().state,
        UnitState::Merged
    );
    let hits = search(&shard_dir);
    assert!(
        !hits.is_empty(),
        "the live C4 forecasts are searchable after one cycle"
    );
    let shard = Connection::open(&promoted.shard_path).expect("open promoted shard");
    let top_text: String = shard
        .query_row(
            "SELECT text FROM chunks WHERE id = ?1",
            [hits[0].0],
            |row| row.get(0),
        )
        .expect("top result text");
    assert!(
        top_text.contains("quota_exhaustion"),
        "quota query ranks a live forecast first: {top_text:?}"
    );
    assert_eq!(hits.len(), promoted.chunks);

    let _ = std::fs::remove_dir_all(&dir);
}
