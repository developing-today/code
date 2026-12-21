#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::creator_growth::{
    AuthorGrowth, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError, RETENTION_MIN_BUCKET,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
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
fn growth_builder_rejects_invalid_author_and_roundtrips_json() {
    assert!(matches!(
        GrowthBuilder::new("bad", 1_000),
        Err(GrowthError::Author)
    ));
    assert_eq!(RETENTION_MIN_BUCKET, 5);

    let author = author_hex(11);
    let mut builder = GrowthBuilder::new(&author, 25_000).unwrap();
    let j = minimal_journal("growth-world");
    builder.add_world("growth-world", j.as_slice()).unwrap();

    let growth = builder.finish();
    assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
    let wg = growth.world("growth-world").unwrap();
    assert_eq!(wg.total_joins, 0);
    assert!(wg.buckets.is_empty());

    let encoded = growth.to_json().unwrap();
    let decoded = AuthorGrowth::from_json(&encoded).unwrap();
    assert_eq!(decoded, growth);
}
