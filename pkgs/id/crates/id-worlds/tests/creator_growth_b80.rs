#![allow(clippy::unwrap_used, clippy::expect_used)]

// ABI scope: Rust host-side integration test verifying `AuthorGrowth`
// and `GrowthBuilder` daily join aggregation over JSONL journal streams
// in `id-worlds`. Exercises host Rust types only and invokes no Wasm32
// guest exports from `../../../examples/roc-world/ABI.md` (`plaza_*`),
// `../../../examples/roc-web-wasm/ABI.md` (`web_*`), or
// `../../../examples/roc-stdio/platform.roc`.

use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use id_worlds::world::MAX_JOURNAL_VERSION;
use id_worlds::world_session::encode_hex;

fn author_hex() -> String {
    let key = SigningKey::from_bytes(&[15_u8; 32]);
    encode_hex(&key.verifying_key().to_bytes())
}

#[test]
fn aggregates_daily_joins_and_round_trips_json() {
    let author = author_hex();
    let day0 = 1_795_000_000_000_u64;
    let mut lines = format!(
        "{}\n",
        serde_json::json!({"entry": "created", "world_id": "w-growth", "version": MAX_JOURNAL_VERSION})
    );
    for id in 1..=3_u64 {
        lines.push_str(&format!(
            "{}\n",
            serde_json::json!({
                "entry": "issued",
                "participant": {"id": id, "display_name": format!("u{id}")},
                "digest": "cd".repeat(32),
                "scopes": 1,
                "issued_at": day0 + id * 1000
            })
        ));
    }

    let mut builder = GrowthBuilder::new(&author, day0 + 50_000).unwrap();
    builder
        .add_world("w-growth", Cursor::new(lines.as_bytes()))
        .unwrap();
    let growth = builder.finish();
    assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
    assert!(RETENTION_MIN_BUCKET >= 5);

    let wg = growth.world("w-growth").unwrap();
    assert_eq!(wg.total_joins, 3);
    assert_eq!(wg.buckets.len(), 1);
    assert_eq!(wg.buckets[0].joins, 3);
    assert!(matches!(
        wg.buckets[0].returning,
        BucketCount::BelowThreshold
    ));

    let json = growth.to_json().unwrap();
    let decoded = AuthorGrowth::from_json(&json).unwrap();
    assert_eq!(decoded.world("w-growth").unwrap().total_joins, 3);
}

#[test]
fn rejects_invalid_author_and_wrong_world_header() {
    assert!(matches!(
        GrowthBuilder::new("short", 0),
        Err(GrowthError::Author)
    ));
    let author = author_hex();
    let mut builder = GrowthBuilder::new(&author, 100).unwrap();
    let wrong = format!(
        "{}\n",
        serde_json::json!({"entry": "created", "world_id": "other", "version": MAX_JOURNAL_VERSION})
    );
    let err = builder
        .add_world("expected", Cursor::new(wrong.as_bytes()))
        .unwrap_err();
    assert!(matches!(err, GrowthError::WrongWorld { .. }));
}
