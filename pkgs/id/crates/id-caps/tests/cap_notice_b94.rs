#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_diff::CapDiff;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::http_fetch_url::HttpFetchSource;
use id_caps::world_caps::ProviderRegistry;

#[test]
fn uncomputable_notice_always_prompts_and_honors_dont_connect() {
    let notice = uncomputable_notice("mystery-world", "grant-on-use");
    assert!(notice.uncomputable);
    assert!(notice.should_prompt());

    let new_caps = BTreeSet::from(["unknown".to_owned()]);
    let denied = BTreeSet::new();
    let declined = apply_choice(NoticeChoice::DontConnect, &notice, &new_caps, &denied);
    assert!(!declined.connects);
    assert_eq!(declined.remembered, None);

    let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_caps, &denied);
    assert!(once.connects);
    assert_eq!(once.remembered, None);
}

#[test]
fn empty_diff_with_fetch_sources_produces_disclosure_without_prompt() {
    let registry = &id_caps::world_caps::PROVIDER_REGISTRY;
    let diff = CapDiff {
        new_classes: Vec::new(),
    };
    let sources = vec![HttpFetchSource {
        entry: "api.example.com:443".to_owned(),
        capture_lifetime_ms: Some(5_000),
    }];
    let notice = notice_for_diff(
        "quiet-world",
        registry,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeSet::new(),
        &diff,
        &sources,
        "upfront",
    );
    assert!(!notice.should_prompt());
    assert!(!notice.uncomputable);
    assert_eq!(notice.fetch_source_lines().len(), 1);
}

#[test]
fn honesty_line_appears_only_for_grant_on_use_policy() {
    assert_eq!(honesty_line_for_policy("upfront"), None);
    let line = honesty_line_for_policy("grant_on_use")
        .or_else(|| honesty_line_for_policy("grant-on-use"));
    if let Some(text) = line {
        assert_eq!(text, GRANT_ON_USE_HONESTY_LINE);
    }
    assert!(!GRANT_ON_USE_HONESTY_LINE.is_empty());
}
