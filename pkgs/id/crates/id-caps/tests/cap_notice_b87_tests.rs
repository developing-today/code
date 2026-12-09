#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::cap_notice::{
    CapNotice, GRANT_ON_USE_HONESTY_LINE, NoticeLine, honesty_line_for_policy, uncomputable_notice,
};
use id_caps::http_fetch_url::HttpFetchSource;

#[test]
fn honesty_line_only_appears_for_grant_on_use_policy() {
    assert_eq!(
        honesty_line_for_policy("grant-on-use"),
        Some(GRANT_ON_USE_HONESTY_LINE)
    );
    assert_eq!(honesty_line_for_policy("declared"), None);
    assert_eq!(honesty_line_for_policy(""), None);
}

#[test]
fn uncomputable_notice_always_prompts() {
    let notice = uncomputable_notice("Demo World", "grant-on-use");
    assert_eq!(notice.world_name, "Demo World");
    assert!(notice.uncomputable);
    assert!(notice.grant_on_use);
    assert!(notice.should_prompt());
}

#[test]
fn cap_notice_deniable_classes_and_fetch_source_lines() {
    let notice = CapNotice {
        world_name: "Test World".to_string(),
        client_side: vec![
            NoticeLine {
                class: "device.location".to_string(),
                message: "Read location".to_string(),
                deniable: true,
                load_bearing: false,
            },
            NoticeLine {
                class: "device.screen".to_string(),
                message: "Draw screen".to_string(),
                deniable: false,
                load_bearing: true,
            },
        ],
        server_side: Vec::new(),
        fetch_sources: vec![HttpFetchSource {
            entry: "https://api.example.com/v1/".to_string(),
            capture_lifetime_ms: Some(60_000),
        }],
        grant_on_use: false,
        uncomputable: false,
    };

    assert!(notice.should_prompt());
    let deniable = notice.deniable_classes();
    assert!(deniable.contains("device.location"));
    assert!(!deniable.contains("device.screen"));
    assert_eq!(notice.fetch_source_lines().len(), 1);
}
