#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_notice::{
    apply_choice, honesty_line_for_policy, uncomputable_notice, NoticeChoice,
    GRANT_ON_USE_HONESTY_LINE,
};

#[test]
fn honesty_line_only_appears_for_grant_on_use_policy() {
    assert_eq!(
        honesty_line_for_policy("grant-on-use"),
        Some(GRANT_ON_USE_HONESTY_LINE)
    );
    assert_eq!(honesty_line_for_policy("explicit"), None);
    assert_eq!(honesty_line_for_policy("deny-all"), None);
}

#[test]
fn uncomputable_notice_always_prompts_and_records_policy() {
    let notice = uncomputable_notice("demo-world", "grant-on-use");
    assert!(notice.uncomputable);
    assert!(notice.grant_on_use);
    assert!(notice.should_prompt());
    assert!(notice.deniable_classes().is_empty());
}

#[test]
fn apply_choice_respects_dont_connect_connect_once_and_remember() {
    let notice = uncomputable_notice("demo-world", "explicit");
    let new_caps = BTreeSet::from(["time.now".to_owned()]);
    let denied = BTreeSet::new();

    let refuse = apply_choice(NoticeChoice::DontConnect, &notice, &new_caps, &denied);
    assert!(!refuse.connects);
    assert_eq!(refuse.remembered, None);

    let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_caps, &denied);
    assert!(once.connects);
    assert_eq!(once.remembered, None);

    let remember = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_caps, &denied);
    assert!(remember.connects);
    assert_eq!(remember.remembered, Some(new_caps));
}
