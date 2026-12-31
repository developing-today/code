//! Integration tests for `id-bridge-irc::line` RFC 1459 / IRCv3 framing,
//! wire serialization, and error boundaries (`Refs #18845`).

use std::collections::BTreeMap;
use std::error::Error;

use id_bridge_irc::line::{Line, LineError, MAX_CHANNEL_LEN, MAX_LINE_BYTES, MAX_NICK_LEN, parse};

#[test]
fn parse_and_to_wire_line_roundtrip_tags_prefix_and_trailing() -> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_LINE_BYTES, 8191 + 512);
    assert_eq!(MAX_CHANNEL_LEN, 50);
    assert_eq!(MAX_NICK_LEN, 32);

    let raw = "@id=msg-42;note=hello\\sworld\\:semicolon :alice!u@host.example privmsg #roc :hi there\r\n";
    let parsed = parse(raw)?;
    assert_eq!(parsed.command, "PRIVMSG");
    assert!(!parsed.is_numeric());
    assert_eq!(parsed.source_nick(), Some("alice"));
    assert_eq!(parsed.source_user_host(), Some(("u", "host.example")));
    assert_eq!(parsed.tag("id"), Some("msg-42"));
    assert_eq!(parsed.tag("note"), Some("hello world;semicolon"));
    assert_eq!(parsed.params, vec!["#roc", "hi there"]);
    assert_eq!(parsed.trailing(), Some("hi there"));

    let wire = parsed.to_wire_line()?;
    assert!(wire.ends_with("\r\n"));
    let reparsed = parse(&wire)?;
    assert_eq!(reparsed, parsed);

    let numeric = parse(":irc.example 001 alice :Welcome\r\n")?;
    assert!(numeric.is_numeric());
    assert_eq!(numeric.source_nick(), Some("irc.example"));
    assert_eq!(numeric.source_user_host(), None);
    Ok(())
}

#[test]
fn line_parse_and_wire_reject_empty_missing_command_controls_and_oversize() {
    assert_eq!(parse(""), Err(LineError::Empty));
    assert_eq!(parse("\r\n"), Err(LineError::Empty));
    assert_eq!(parse(":alice!u@host"), Err(LineError::NoCommand));
    assert_eq!(parse("@tag=1 "), Err(LineError::NoCommand));
    assert_eq!(
        parse("PRIVMSG #roc :bad\0nul"),
        Err(LineError::ControlCharacter)
    );
    assert_eq!(
        parse("PRIVMSG #roc :bad\rinline"),
        Err(LineError::ControlCharacter)
    );

    let too_long = format!("PRIVMSG #roc :{}", "a".repeat(MAX_LINE_BYTES));
    assert!(matches!(parse(&too_long), Err(LineError::TooLong(_))));

    let empty_cmd = Line {
        tags: BTreeMap::new(),
        prefix: None,
        command: String::new(),
        params: Vec::new(),
    };
    assert_eq!(empty_cmd.to_wire_line(), Err(LineError::NoCommand));

    let ctl_param = Line {
        tags: BTreeMap::new(),
        prefix: None,
        command: String::from("PRIVMSG"),
        params: vec![String::from("#roc"), String::from("line1\nline2")],
    };
    assert_eq!(ctl_param.to_wire_line(), Err(LineError::ControlCharacter));
}
