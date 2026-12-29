#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bridge_irc::line::{
    Channel, Line, LineError, MAX_CHANNEL_LEN, MAX_LINE_BYTES, MAX_NICK_LEN, NameError,
    escape_tag_value, fold, parse,
};

#[test]
fn parse_and_wire_roundtrip_preserves_tags_prefix_and_trailing() {
    let raw = "@id=msg-42;reply=a\\sb\\:c :alice!u@host.example PRIVMSG #dev :hello world\r\n";
    let line = parse(raw).unwrap();
    assert_eq!(line.command, "PRIVMSG");
    assert_eq!(line.source_nick(), Some("alice"));
    assert_eq!(line.source_user_host(), Some(("u", "host.example")));
    assert_eq!(line.tag("id"), Some("msg-42"));
    assert_eq!(line.tag("reply"), Some("a b;c"));
    assert_eq!(line.trailing(), Some("hello world"));
    assert!(!line.is_numeric());

    let wire = line.to_wire_line().unwrap();
    assert!(wire.ends_with("\r\n"));
    let reparsed = parse(&wire).unwrap();
    assert_eq!(reparsed, line);
}

#[test]
fn parse_and_wire_reject_empty_control_chars_missing_command_and_oversize() {
    assert_eq!(parse(""), Err(LineError::Empty));
    assert_eq!(parse("\r\n"), Err(LineError::Empty));
    assert_eq!(parse(":srv.example\r\n"), Err(LineError::NoCommand));
    assert_eq!(
        parse("PRIVMSG #dev :bad\0byte\r\n"),
        Err(LineError::ControlCharacter)
    );
    assert_eq!(
        parse("PRIVMSG #dev :bad\nmid\r\n"),
        Err(LineError::ControlCharacter)
    );

    let oversize = "A".repeat(MAX_LINE_BYTES + 1);
    assert_eq!(
        parse(&oversize),
        Err(LineError::TooLong(MAX_LINE_BYTES + 1))
    );

    let empty_cmd = Line::default();
    assert_eq!(empty_cmd.to_wire_line(), Err(LineError::NoCommand));

    let numeric = parse(":srv.example 001 alice :welcome\r\n").unwrap();
    assert!(numeric.is_numeric());
    assert_eq!(numeric.source_user_host(), None);
}

#[test]
fn rfc1459_fold_channel_validation_and_tag_escaping() {
    assert_eq!(MAX_CHANNEL_LEN, 50);
    assert_eq!(MAX_NICK_LEN, 32);
    assert_eq!(fold(r"Alice[Bot]\~"), "alice{bot}|^");
    assert_eq!(escape_tag_value("a;b c\\d\r\n"), r"a\:b\sc\\d\r\n");

    let ch1 = Channel::new("#Dev[Ops]").unwrap();
    let ch2 = Channel::new("#dev{ops}").unwrap();
    assert_eq!(ch1, ch2);
    assert_eq!(ch1.as_str(), "#dev{ops}");

    assert_eq!(
        Channel::new("dev"),
        Err(NameError::Channel("dev".to_owned()))
    );
    assert_eq!(Channel::new("#"), Err(NameError::Channel("#".to_owned())));
    assert_eq!(
        Channel::new("#a,b"),
        Err(NameError::Channel("#a,b".to_owned()))
    );
    assert_eq!(
        Channel::new("#a b"),
        Err(NameError::Channel("#a b".to_owned()))
    );
}
