#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::link::next_link;

#[test]
fn next_link_parses_rel_next_and_ignores_other_relations() {
    let header = r#"<https://api.github.com/items?page=2>; rel="next", <https://api.github.com/items?page=5>; rel="last""#;
    assert_eq!(
        next_link(header).as_deref(),
        Some("https://api.github.com/items?page=2")
    );

    let last_only = r#"<https://api.github.com/items?page=1>; rel="prev""#;
    assert!(next_link(last_only).is_none());
    assert!(next_link("").is_none());
}
