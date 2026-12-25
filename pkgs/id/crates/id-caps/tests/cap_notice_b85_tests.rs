#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{BaselineHistoryKind, BaselineStore, CapBaseline};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, grant_page_listing,
    honesty_line_for_policy, uncomputable_notice,
};

#[test]
fn honesty_line_is_returned_only_for_grant_on_use_policy() {
    assert_eq!(
        honesty_line_for_policy("grant-on-use"),
        Some(GRANT_ON_USE_HONESTY_LINE)
    );
    assert_eq!(honesty_line_for_policy("static"), None);
}

#[test]
fn uncomputable_notice_prompts_and_dont_connect_refuses_connection() {
    let notice = uncomputable_notice("demo-world", "grant-on-use");
    assert_eq!(notice.world_name, "demo-world");
    assert!(notice.uncomputable);
    assert!(notice.grant_on_use);
    assert!(notice.should_prompt());

    let new_set = BTreeSet::from([CLASS_CHAT_READ.to_owned()]);
    let denied = BTreeSet::new();
    let applied = apply_choice(NoticeChoice::DontConnect, &notice, &new_set, &denied);
    assert!(!applied.connects);
    assert!(applied.remembered.is_none());
}

#[test]
fn grant_page_listing_projects_baselines_from_store() {
    let mut store = BaselineStore::new();
    store.insert(CapBaseline::establish(
        "world-z",
        "rel-9",
        BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    ));
    let listing = grant_page_listing(&store);
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].world_id, "world-z");
    assert_eq!(listing[0].release_identity, "rel-9");
    assert!(!listing[0].current.is_empty());
}
