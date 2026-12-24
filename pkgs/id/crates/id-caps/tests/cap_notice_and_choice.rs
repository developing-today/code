#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{BaselineHistoryKind, BaselineStore, CapBaseline};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_FS_READ_SELECTED, CLASS_NET_OUT};
use id_caps::cap_diff::compare;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, grant_page_listing,
    honesty_line_for_policy, notice_for_diff, uncomputable_notice,
};
use id_caps::http_fetch_url::HttpFetchSource;
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn honesty_line_and_uncomputable_notice_behavior() {
    assert_eq!(
        honesty_line_for_policy("grant-on-use"),
        Some(GRANT_ON_USE_HONESTY_LINE)
    );
    assert_eq!(honesty_line_for_policy("declared-only"), None);

    let uncomp = uncomputable_notice("mystery-world", "grant-on-use");
    assert!(uncomp.uncomputable);
    assert!(uncomp.grant_on_use);
    assert!(uncomp.should_prompt());
}

#[test]
fn notice_for_diff_apply_choice_and_grant_page_listing() {
    let baseline = BTreeSet::new();
    // The load-bearing scenario needs a client-side class:
    // client.file.read (fs.read_selected) is a Client provider;
    // chat.read/net.out names are all host-side (disclosure only).
    let new_set = BTreeSet::from([CLASS_FS_READ_SELECTED, CLASS_NET_OUT]);
    let diff = compare(&baseline, &new_set);
    // chat.history is the declared name in the new chat.read class
    // (chat.say belongs to chat.write).
    let declared = BTreeSet::from(["client.file.read".to_owned()]);
    let optional = BTreeSet::new();
    let load_bearing = BTreeSet::from([CLASS_FS_READ_SELECTED]);
    let fetch_sources = vec![HttpFetchSource {
        entry: "example.com".to_owned(),
        capture_lifetime_ms: None,
    }];

    let notice = notice_for_diff(
        "arena",
        &PROVIDER_REGISTRY,
        &declared,
        &optional,
        &load_bearing,
        &diff,
        &fetch_sources,
        "declared-only",
    );
    assert!(notice.should_prompt());
    assert_eq!(notice.fetch_source_lines().len(), 1);

    let new_owned = BTreeSet::from([CLASS_FS_READ_SELECTED.to_owned(), CLASS_NET_OUT.to_owned()]);
    let refused = apply_choice(
        NoticeChoice::ConnectAndRemember,
        &notice,
        &new_owned,
        &BTreeSet::from([CLASS_FS_READ_SELECTED]),
    );
    assert!(!refused.connects);
    assert!(refused.load_bearing_refusal);

    let accepted = apply_choice(
        NoticeChoice::ConnectAndRemember,
        &notice,
        &new_owned,
        &BTreeSet::new(),
    );
    assert!(accepted.connects);
    assert!(accepted.remembered.is_some());

    let mut store = BaselineStore::new();
    store.insert(CapBaseline::establish(
        "arena",
        "rel-1",
        new_owned,
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-01-01T00:00:00Z",
    ));
    let listing = grant_page_listing(&store);
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].world_id, "arena");
}
