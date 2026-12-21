#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder,
    IndexQuery, IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;

fn author_hex() -> String {
    let key = SigningKey::from_bytes(&[16_u8; 32]);
    encode_hex(&key.verifying_key().to_bytes())
}

fn header(world_id: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({"entry": "created", "world_id": world_id, "version": MAX_JOURNAL_VERSION})
    )
}

#[test]
fn builds_index_checks_staleness_and_rebuilds_when_changed() {
    let author = author_hex();
    let j = header("world-idx");
    let mut builder = AuthorIndexBuilder::new(&author, 1_000).unwrap();
    builder
        .add_world("world-idx", Cursor::new(j.as_bytes()), &Records::default())
        .unwrap();
    let idx = builder.finish();
    assert_eq!(idx.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
    let entry = idx.world("world-idx").unwrap();
    assert_eq!(entry.journal_bytes, j.len() as u64);

    let mut current = BTreeMap::new();
    current.insert("world-idx".to_owned(), entry.journal_bytes);
    assert!(idx.staleness(&current).is_fresh());

    let stored = idx.to_json().unwrap();
    let (_loaded, status) =
        fresh_or_rebuild::<IndexError>(Some(&stored), &author, &current, || {
            AuthorIndexBuilder::new(&author, 2_000).map(AuthorIndexBuilder::finish)
        })
        .unwrap();
    assert!(matches!(status, IndexStatus::Fresh));

    current.insert("world-idx".to_owned(), entry.journal_bytes + 42);
    let (_rebuilt, status2) =
        fresh_or_rebuild::<IndexError>(Some(&stored), &author, &current, || {
            AuthorIndexBuilder::new(&author, 2_000).map(AuthorIndexBuilder::finish)
        })
        .unwrap();
    assert!(matches!(
        status2,
        IndexStatus::Rebuilt(RebuildReason::Stale(_))
    ));
}

#[test]
fn search_query_and_json_round_trip() {
    let author = author_hex();
    let idx = AuthorIndexBuilder::new(&author, 500).unwrap().finish();
    let query = IndexQuery {
        text: None,
        tag: None,
        state: None,
        world_id: None,
        order: IndexOrder::Name,
    };
    assert!(idx.search(&query).is_empty());
    assert!(idx.by_world().is_empty());

    let encoded = idx.to_json().unwrap();
    let parsed = AuthorIndex::from_json(&encoded).unwrap();
    assert_eq!(parsed.author, author);
}
