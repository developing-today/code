#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;

fn author_hex() -> String {
    let key = SigningKey::from_bytes(&[11_u8; 32]);
    encode_hex(&key.verifying_key().to_bytes())
}

fn journal_lines(world_id: &str) -> String {
    let header = serde_json::json!({
        "entry": "created",
        "world_id": world_id,
        "version": MAX_JOURNAL_VERSION
    });
    let issued = serde_json::json!({
        "entry": "issued",
        "participant": {"id": 1, "display_name": "alice"},
        "digest": "ab".repeat(32),
        "scopes": 1,
        "issued_at": 1_795_000_001_000_u64
    });
    let revoked = serde_json::json!({
        "entry": "revoked",
        "participant_id": 1,
        "revoked_at": 1_795_000_002_000_u64
    });
    format!("{header}\n{issued}\n{revoked}\n")
}

#[test]
fn builds_dashboard_and_round_trips_json() {
    let author = author_hex();
    let mut builder = DashboardBuilder::new(&author, 1_795_000_010_000).unwrap();
    let journal = journal_lines("world-dash-1");
    let records = Records::default();
    builder
        .add_world("world-dash-1", Cursor::new(journal.as_bytes()), &records)
        .unwrap();

    let dash = builder.finish(None);
    assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
    assert_eq!(dash.totals.worlds, 1);
    assert_eq!(dash.totals.joins_issued, 1);
    assert_eq!(dash.totals.joins_revoked, 1);

    let world = dash.world("world-dash-1").unwrap();
    assert_eq!(world.joins_issued, 1);
    assert_eq!(world.joins_revoked, 1);
    assert!(!world.torn_tail);

    let json = dash.to_json().unwrap();
    let parsed = AuthorDashboard::from_json(&json).unwrap();
    assert_eq!(parsed.author, author);
    assert_eq!(parsed.totals.worlds, 1);
}

#[test]
fn rejects_bad_author_and_duplicate_world() {
    assert!(matches!(
        DashboardBuilder::new("not-hex", 100),
        Err(DashboardError::Author)
    ));
    let author = author_hex();
    let mut builder = DashboardBuilder::new(&author, 100).unwrap();
    let journal = journal_lines("w-dup");
    let records = Records::default();
    builder
        .add_world("w-dup", Cursor::new(journal.as_bytes()), &records)
        .unwrap();
    let dup = builder.add_world("w-dup", Cursor::new(journal.as_bytes()), &records);
    assert!(matches!(dup, Err(DashboardError::DuplicateWorld(_))));
}
