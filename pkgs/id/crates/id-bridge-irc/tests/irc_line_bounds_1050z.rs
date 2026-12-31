//! Additive integration tests for `id_bridge_irc::line` wire-framing bounds,
//! control-character rejection, `IRCv3` tag round-tripping, and prefix parsing.

use std::collections::BTreeMap;

use id_bridge_irc::line::{Line, LineError, MAX_CHANNEL_LEN, MAX_LINE_BYTES, MAX_NICK_LEN, parse};

#[test]
fn line_bounds_and_control_character_rejection() {
    assert_eq!(MAX_LINE_BYTES, 8191 + 512);
    assert_eq!(MAX_CHANNEL_LEN, 50);
    assert_eq!(MAX_NICK_LEN, 32);

    assert_eq!(parse(""), Err(LineError::Empty));
    assert_eq!(parse("   \r\n"), Err(LineError::Empty));
    assert_eq!(
        parse("PRIVMSG #a :hi\0there"),
        Err(LineError::ControlCharacter)
    );
    assert_eq!(
        parse("PRIVMSG #a :hi\nthere\r\n"),
        Err(LineError::ControlCharacter)
    );

    let oversize = format!("PRIVMSG #a :{}", "x".repeat(MAX_LINE_BYTES));
    assert_eq!(parse(&oversize), Err(LineError::TooLong(oversize.len())));

    // Formatting a Line with empty command or embedded control bytes is rejected.
    assert_eq!(Line::default().to_wire_line(), Err(LineError::NoCommand));
    let bad_param = Line {
        command: "PRIVMSG".to_owned(),
        params: vec!["#ops".to_owned(), "line1\nline2".to_owned()],
        ..Line::default()
    };
    assert_eq!(bad_param.to_wire_line(), Err(LineError::ControlCharacter));
}

#[test]
fn wire_round_trip_preserves_tags_prefix_and_trailing_colon() -> Result<(), LineError> {
    let mut tags = BTreeMap::new();
    tags.insert("msgid".to_owned(), "msg-1050z".to_owned());
    tags.insert("label".to_owned(), "alpha;beta gamma".to_owned());
    tags.insert("flag".to_owned(), String::new());

    let original = Line {
        tags,
        prefix: Some("alice!user@host.example".to_owned()),
        command: "privmsg".to_owned(),
        params: vec!["#cloud".to_owned(), ":leading colon payload".to_owned()],
    };
    let wire = original.to_wire_line()?;
    assert!(wire.ends_with("\r\n"));

    let parsed = parse(&wire)?;
    assert_eq!(parsed.command, "PRIVMSG");
    assert!(!parsed.is_numeric());
    assert_eq!(parsed.source_nick(), Some("alice"));
    assert_eq!(parsed.source_user_host(), Some(("user", "host.example")));
    assert_eq!(parsed.tag("msgid"), Some("msg-1050z"));
    assert_eq!(parsed.tag("label"), Some("alpha;beta gamma"));
    assert_eq!(parsed.tag("flag"), Some(""));
    assert_eq!(parsed.trailing(), Some(":leading colon payload"));

    let numeric = parse(":irc.example 001 alice :Welcome\r\n")?;
    assert!(numeric.is_numeric());
    assert_eq!(numeric.source_nick(), Some("irc.example"));
    assert_eq!(numeric.source_user_host(), None);
    Ok(())
}
