#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::invite::Invite;

#[test]
fn invite_url_and_https_path_round_trip() {
    let key = "a".repeat(64);
    let node = "b".repeat(64);
    let inv = Invite::new(&key, &node, "Alice").unwrap();
    let url = inv.url();
    let parsed = Invite::parse(&url).unwrap();
    assert_eq!(parsed, inv);

    let https_path = inv.https_path();
    assert!(!https_path.is_empty());
    let query = https_path.split_once('?').map(|(_, q)| q).unwrap_or("");
    if !query.is_empty() {
        assert_eq!(Invite::from_query(query).unwrap(), inv);
    }
}

#[test]
fn invite_rejects_empty_and_control_char_names() {
    let key = "a".repeat(64);
    let node = "b".repeat(64);
    assert!(Invite::new(&key, &node, "").is_err());
    assert!(Invite::new(&key, &node, "bad\nname").is_err());
    assert!(Invite::new("not-hex", &node, "Alice").is_err());
}

#[test]
fn invite_parse_rejects_malformed_inputs() {
    assert!(Invite::parse("").is_err());
    assert!(Invite::parse("http://example.com/nope").is_err());
    assert!(Invite::from_query("foo=bar").is_err());
}
