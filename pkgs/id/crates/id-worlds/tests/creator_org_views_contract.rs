#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{AuthorIndexBuilder, IndexStatus};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, ViewRequest, ViewUnavailable,
    check_schema_version,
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
fn organization_view_builds_json_and_text_with_unavailable_schedule() {
    let author = author_hex(31);
    let j = minimal_journal("org-world");
    let mut builder = AuthorIndexBuilder::new(&author, 100_000).unwrap();
    builder
        .add_world("org-world", j.as_slice(), &Records::new())
        .unwrap();
    let index = builder.finish();

    let mut req = ViewRequest::new(100_500);
    req.grouping = Grouping::State;
    let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

    assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
    assert_eq!(view.totals.worlds, 1);
    assert_eq!(
        view.announcements,
        Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
    );
    assert!(view.announcements.value().is_none());

    let text = view.to_text();
    assert!(text.contains("org-world"));

    let json_str = view.to_json().unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));
}
