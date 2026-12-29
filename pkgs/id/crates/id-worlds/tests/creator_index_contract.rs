#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// ABI scope: Rust host-side integration test verifying `AuthorIndex`,
// `AuthorIndexBuilder`, and `fresh_or_rebuild` over JSONL `JournalEntry`
// streams in `id-worlds`. Exercises host Rust types only and invokes no
// Wasm32 guest exports from `../../../examples/roc-world/ABI.md` (`plaza_*`),
// `../../../examples/roc-web-wasm/ABI.md` (`web_*`), or
// `../../../examples/roc-stdio/platform.roc`.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexQuery,
    IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;

fn author_hex(seed: u8) -> String {
    encode_hex(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn minimal_journal(world_id: &str) -> Vec<u8> {
    let entry = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    let mut buf = serde_json::to_vec(&entry).unwrap();
    buf.push(b'\n');
    buf
}

#[test]
fn author_index_tracks_staleness_and_rebuilds_when_missing_or_stale() {
    assert!(matches!(
        AuthorIndexBuilder::new("bad", 0),
        Err(IndexError::Author)
    ));

    let author = author_hex(21);
    let j = minimal_journal("w-index");
    let mut builder = AuthorIndexBuilder::new(&author, 50_000).unwrap();
    builder
        .add_world("w-index", j.as_slice(), &Records::new())
        .unwrap();
    let index = builder.finish();
    assert_eq!(index.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
    assert!(index.search(&IndexQuery::default()).is_empty());

    let mut current = BTreeMap::new();
    current.insert("w-index".to_owned(), j.len() as u64);
    assert!(index.staleness(&current).is_fresh());

    let json = index.to_json().unwrap();
    let (loaded, status) =
        fresh_or_rebuild::<()>(Some(&json), &author, &current, || Ok(index.clone())).unwrap();
    assert_eq!(status, IndexStatus::Fresh);
    assert_eq!(loaded, index);

    current.insert("w-added".to_owned(), 64);
    let (_, stale_status) =
        fresh_or_rebuild::<()>(Some(&json), &author, &current, || Ok(index.clone())).unwrap();
    assert!(matches!(
        stale_status,
        IndexStatus::Rebuilt(RebuildReason::Stale(_))
    ));

    let (_, missing_status) = fresh_or_rebuild::<()>(None, &author, &current, || {
        Ok(AuthorIndex::from_json(&json).unwrap())
    })
    .unwrap();
    assert_eq!(missing_status, IndexStatus::Rebuilt(RebuildReason::Missing));
}
