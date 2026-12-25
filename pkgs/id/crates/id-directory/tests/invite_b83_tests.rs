#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::invite::Invite;

#[test]
fn invite_url_and_https_path_roundtrip() {
    let key = "a".repeat(64);
    let node = "b".repeat(64);
    let invite = Invite::new(&key, &node, "Alice").expect("valid invite");
    assert_eq!(invite.name, "Alice");

    let url = invite.url();
    assert!(url.starts_with("id:invite?"));
    let parsed = Invite::parse(&url).expect("parse invite url");
    assert_eq!(parsed, invite);

    let https_path = invite.https_path();
    let query = https_path
        .split_once('?')
        .map(|(_, q)| q)
        .expect("https_path contains query");
    assert_eq!(Invite::from_query(query).expect("parse query"), invite);
}

#[test]
fn invite_refuses_empty_name_and_control_characters() {
    let key = "c".repeat(64);
    let node = "d".repeat(64);
    assert!(Invite::new(&key, &node, "   ").is_err());
    assert!(Invite::new(&key, &node, "bad\nname").is_err());
    assert!(Invite::new(&key, &node, "bad\u{202e}bidi").is_err());
}

#[test]
fn invite_refuses_bad_hex_keys_and_wrong_scheme() {
    let valid = "e".repeat(64);
    assert!(Invite::new("not-hex", &valid, "Bob").is_err());
    assert!(Invite::new(&valid, "short", "Bob").is_err());
    assert!(Invite::parse("https://example.test/invite").is_err());
}
