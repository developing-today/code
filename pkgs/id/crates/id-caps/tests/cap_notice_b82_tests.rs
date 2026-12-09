#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::BaselineStore;
use id_caps::cap_class::CLASS_UNKNOWN;
use id_caps::cap_diff::CapDiff;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, grant_page_listing, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn honesty_line_triggers_only_for_grant_on_use() {
    assert!(!GRANT_ON_USE_HONESTY_LINE.is_empty());
    assert_eq!(
        honesty_line_for_policy("grant_on_use"),
        Some(GRANT_ON_USE_HONESTY_LINE)
    );
    assert_eq!(honesty_line_for_policy("strict"), None);
}

#[test]
fn uncomputable_notice_always_prompts_with_unknown_class() {
    let notice = uncomputable_notice("my-world", "grant_on_use");
    assert!(notice.should_prompt());
    assert!(notice.uncomputable);
    assert!(notice.grant_on_use);
    assert!(notice.fetch_source_lines().is_empty());
    assert_eq!(notice.deniable_classes(), BTreeSet::from([CLASS_UNKNOWN]));
}

#[test]
fn empty_diff_notice_does_not_prompt_and_empty_grant_listing() {
    let empty_owned = BTreeSet::new();
    let empty_str = BTreeSet::new();
    let diff = CapDiff {
        new_classes: vec![],
    };
    let notice = notice_for_diff(
        "quiet-world",
        &PROVIDER_REGISTRY,
        &empty_owned,
        &empty_owned,
        &empty_str,
        &diff,
        &[],
        "strict",
    );
    assert!(!notice.should_prompt());
    assert!(!notice.grant_on_use);

    let store = BaselineStore::new();
    assert!(grant_page_listing(&store).is_empty());
    assert_ne!(NoticeChoice::ConnectOnce, NoticeChoice::DontConnect);
    assert_ne!(NoticeChoice::ConnectAndRemember, NoticeChoice::DontConnect);
}
