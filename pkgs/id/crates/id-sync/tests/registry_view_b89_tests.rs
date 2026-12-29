#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::Standing;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
    statements,
};

fn signed_world(seed: u8, name: &str, tag: &str) -> SignedAnnouncement {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "View test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec![tag.to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 10_000,
        seq: 1,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&sk, ann).unwrap()
}

#[test]
fn normalized_name_and_standing_view_conversion() {
    assert_eq!(normalized_name("  Hello   World "), "hello world");
    assert_eq!(StandingView::from(&Standing::Silent), StandingView::Silent);
    assert_eq!(SHORT_ID_CHARS, 12);
}

#[test]
fn query_and_statements_project_rows_and_lists() {
    let reg_key = SigningKey::from_bytes(&[91; 32]);
    let mut reg = Registry::new(reg_key, "directory policy").unwrap();
    let w1 = signed_world(92, "Cedar Town", "cozy");
    let w2 = signed_world(93, "Iron Forge", "craft");
    reg.include(w1, 1_100).unwrap();
    reg.include(w2, 1_100).unwrap();
    let list = reg.publish(1_200).unwrap();

    let filter = RegistryFilter {
        q: "cedar".to_owned(),
        tag: Some("cozy".to_owned()),
        occupancy: Some(Occupancy::HasRoom),
    };
    let view = query(std::slice::from_ref(&list), &filter, 1_300);
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].name, "Cedar Town");
    assert_eq!(view.rows[0].world_id_short.len(), SHORT_ID_CHARS);
    assert_eq!(view.lists.len(), 1);
    assert!(view.list(&view.lists[0].registry_key).is_some());

    let (ok_lists, refused) = statements(std::slice::from_ref(&list), 1_300);
    assert_eq!(ok_lists.len(), 1);
    assert!(refused.is_empty());
}

#[test]
fn detail_resolves_short_prefix_and_rejects_bad_hex_or_missing() {
    let reg_key = SigningKey::from_bytes(&[94; 32]);
    let mut reg = Registry::new(reg_key, "policy").unwrap();
    let w = signed_world(95, "Harbor", "sea");
    reg.include(w, 1_100).unwrap();
    let list = reg.publish(1_200).unwrap();

    let full_view = query(
        std::slice::from_ref(&list),
        &RegistryFilter::default(),
        1_300,
    );
    let short_id = &full_view.rows[0].world_id_short;

    let found = detail(std::slice::from_ref(&list), short_id, 1_300).unwrap();
    assert_eq!(found.rows.len(), 1);
    assert_eq!(found.rows[0].name, "Harbor");

    assert!(matches!(
        detail(std::slice::from_ref(&list), "not-hex!", 1_300),
        Err(DetailError::NotHex(_))
    ));
    assert!(matches!(
        detail(std::slice::from_ref(&list), "deadbeef", 1_300),
        Err(DetailError::NotFound(_))
    ));
}
