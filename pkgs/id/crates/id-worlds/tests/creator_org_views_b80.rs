#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{AuthorIndexBuilder, IndexStatus};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, ViewRequest, ViewUnavailable,
    check_schema_version,
};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;

fn author_hex() -> String {
    let key = SigningKey::from_bytes(&[17_u8; 32]);
    encode_hex(&key.verifying_key().to_bytes())
}

#[test]
fn builds_org_view_with_unavailable_schedule_and_validates_schema() {
    let author = author_hex();
    let header = format!(
        "{}\n",
        serde_json::json!({"entry": "created", "world_id": "world-org", "version": MAX_JOURNAL_VERSION})
    );
    let mut builder = AuthorIndexBuilder::new(&author, 10_000).unwrap();
    builder
        .add_world(
            "world-org",
            Cursor::new(header.as_bytes()),
            &Records::default(),
        )
        .unwrap();
    let index = builder.finish();

    let mut req = ViewRequest::new(12_000);
    req.grouping = Grouping::State;
    let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

    assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
    assert_eq!(view.totals.worlds, 1);
    assert!(matches!(
        view.announcements,
        Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
    ));
    assert!(view.announcements.value().is_none());
    assert!(!ViewUnavailable::ScheduleNotLoaded.describe().is_empty());

    let text = view.to_text();
    assert!(text.contains("world-org"));

    let json_str = view.to_json().unwrap();
    let val: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert_eq!(check_schema_version(&val), Ok(ORG_VIEW_SCHEMA_VERSION));
}
