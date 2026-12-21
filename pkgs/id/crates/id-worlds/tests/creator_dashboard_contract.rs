#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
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
fn dashboard_builder_rejects_malformed_author_key() {
    let err = DashboardBuilder::new("not-a-hex-key", 1_000).unwrap_err();
    assert!(matches!(err, DashboardError::Author));
}

#[test]
fn dashboard_builds_and_roundtrips_json() {
    let author = author_hex(7);
    let mut builder = DashboardBuilder::new(&author, 1_795_000_000_000).unwrap();
    let j = minimal_journal("plaza-one");
    builder
        .add_world("plaza-one", j.as_slice(), &Records::new())
        .unwrap();

    let dash = builder.finish(None);
    assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
    assert_eq!(dash.totals.worlds, 1);
    assert!(dash.world("plaza-one").is_some());
    assert!(dash.world("missing").is_none());

    let encoded = dash.to_json().unwrap();
    let decoded = AuthorDashboard::from_json(&encoded).unwrap();
    assert_eq!(decoded, dash);
}
