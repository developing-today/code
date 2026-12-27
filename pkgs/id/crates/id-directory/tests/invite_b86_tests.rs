#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::invite::Invite;

fn hex_key(byte: u8) -> String {
    format!("{:02x}", byte).repeat(32)
}

#[test]
fn invite_url_and_https_path_round_trip_with_spaces_and_unicode() {
    let key = hex_key(0xab);
    let node = hex_key(0xcd);
    let invite = Invite::new(&key, &node, "  Alice & Bob  ").expect("valid invite");
    assert_eq!(invite.name, "Alice & Bob");

    let url = invite.url();
    assert!(url.starts_with("id:invite?"));
    assert_eq!(Invite::parse(&url).expect("parse url"), invite);

    let path = invite.https_path();
    assert!(path.starts_with("/invite?"));
    let query = path.strip_prefix("/invite?").unwrap();
    assert_eq!(Invite::from_query(query).expect("parse query"), invite);
}

#[test]
fn invite_rejects_control_characters_and_empty_name() {
    let key = hex_key(0x11);
    let node = hex_key(0x22);
    assert!(Invite::new(&key, &node, "bad\nname").is_err());
    assert!(Invite::new(&key, &node, "   ").is_err());
    assert!(Invite::new("not-hex", &node, "Alice").is_err());
}

#[test]
fn invite_parse_rejects_wrong_scheme_and_duplicate_fields() {
    let key = hex_key(0x33);
    let node = hex_key(0x44);
    assert!(Invite::parse("https://example.com/invite").is_err());

    let dup = format!("key={key}&key={key}&node={node}&name=Alice");
    assert!(Invite::from_query(&dup).is_err());
}
