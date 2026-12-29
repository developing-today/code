//! Integration tests for id-bridge-irc RFC 1459 / IRCv3 line framing and helpers (Refs #18845).

use std::collections::BTreeMap;
use std::error::Error;

use id_bridge_irc::line::{Line, MAX_CHANNEL_LEN, MAX_LINE_BYTES, MAX_NICK_LEN};

#[test]
fn irc_line_constants_and_prefix_extractors_handle_standard_and_edge_prefixes() {
    assert_eq!(MAX_LINE_BYTES, 8191 + 512);
    assert_eq!(MAX_CHANNEL_LEN, 50);
    assert_eq!(MAX_NICK_LEN, 32);

    let mut tags = BTreeMap::new();
    tags.insert("msgid".to_owned(), "abc123".to_owned());
    let msg = Line {
        tags,
        prefix: Some("alice!ident@example.net".to_owned()),
        command: "PRIVMSG".to_owned(),
        params: vec!["#id-dev".to_owned(), "hello world".to_owned()],
    };
    assert_eq!(msg.source_nick(), Some("alice"));
    assert_eq!(msg.source_user_host(), Some(("ident", "example.net")));
    assert_eq!(msg.trailing(), Some("hello world"));
    assert_eq!(msg.tag("msgid"), Some("abc123"));
    assert_eq!(msg.tag("missing"), None);
    assert!(!msg.is_numeric());

    let numeric = Line {
        tags: BTreeMap::new(),
        prefix: Some("irc.example.net".to_owned()),
        command: "001".to_owned(),
        params: vec!["alice".to_owned(), "welcome".to_owned()],
    };
    assert!(numeric.is_numeric());
    assert_eq!(numeric.source_nick(), Some("irc.example.net"));
    assert_eq!(numeric.source_user_host(), None);
}

#[test]
fn irc_line_to_wire_line_formats_and_rejects_control_chars() -> Result<(), Box<dyn Error>> {
    let mut tags = BTreeMap::new();
    tags.insert("time".to_owned(), "2026-12-28T06:52:25Z".to_owned());
    let line = Line {
        tags,
        prefix: Some("alice!u@h".to_owned()),
        command: "privmsg".to_owned(),
        params: vec!["#room".to_owned(), "hello world".to_owned()],
    };
    let wire = line.to_wire_line()?;
    assert!(wire.starts_with("@time=2026-12-28T06:52:25Z :alice!u@h PRIVMSG "));
    assert!(wire.ends_with("\r\n"));

    let empty_cmd = Line::default();
    assert!(empty_cmd.to_wire_line().is_err());

    let injected_crlf = Line {
        tags: BTreeMap::new(),
        prefix: None,
        command: "PRIVMSG".to_owned(),
        params: vec!["#room".to_owned(), "bad\r\nQUIT".to_owned()],
    };
    assert!(injected_crlf.to_wire_line().is_err());
    Ok(())
}
