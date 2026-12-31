//! Integration tests for `id-bridge-irc` RFC 1459 / `IRCv3` line framing,
//! tag escaping roundtrips, and `Channel`/`Nick` folding parity.
//!
//! Refs #18845, #25105.

use std::collections::BTreeMap;

use id_bridge_irc::line::{
    Channel, Line, LineError, MAX_CHANNEL_LEN, MAX_LINE_BYTES, MAX_NICK_LEN, NameError, Nick,
    escape_tag_value, fold, parse,
};

#[test]
fn rfc1459_case_folding_equates_channels_and_nicks() {
    assert_eq!(fold("Alpha[One]\\Two~"), "alpha{one}|two^");

    let ch_upper = Channel::new("#Dev[Core]\\Net~1");
    let ch_lower = Channel::new("#dev{core}|net^1");
    assert!(ch_upper.is_ok());
    assert!(ch_lower.is_ok());
    if let (Ok(a), Ok(b)) = (ch_upper, ch_lower) {
        assert_eq!(a, b);
        assert_eq!(a.as_str(), "#dev{core}|net^1");
        assert_eq!(format!("{a}"), "#dev{core}|net^1");
        assert!(a.is_network());
        assert!(!a.is_local());
    }

    let local = Channel::new("&Local[Ops]");
    assert!(local.is_ok());
    if let Ok(ch) = local {
        assert_eq!(ch.as_str(), "&local{ops}");
        assert!(ch.is_local());
        assert!(!ch.is_network());
    }

    let nick_a = Nick::new("Alice[Work]\\0");
    let nick_b = Nick::new("alice{work}|0");
    assert!(nick_a.is_ok());
    assert!(nick_b.is_ok());
    if let (Ok(a), Ok(b)) = (nick_a, nick_b) {
        assert_eq!(a, b);
        assert_eq!(a.as_str(), "alice{work}|0");
        assert_eq!(format!("{a}"), "alice{work}|0");
    }
}

#[test]
fn channel_and_nick_length_and_character_bounds_are_enforced() {
    let max_chan = format!("#{}", "a".repeat(MAX_CHANNEL_LEN - 1));
    assert!(Channel::new(&max_chan).is_ok());

    let over_chan = format!("#{}", "a".repeat(MAX_CHANNEL_LEN));
    assert_eq!(Channel::new(&over_chan), Err(NameError::Channel(over_chan)));

    for invalid_chan in ["", "#", "&", "general", "#bad space", "#a,b", "#a\x07b"] {
        let res = Channel::new(invalid_chan);
        assert_eq!(res, Err(NameError::Channel(invalid_chan.to_owned())));
        if let Err(err) = res {
            assert!(format!("{err}").contains("not an IRC channel name"));
        }
    }

    let max_nick = "a".repeat(MAX_NICK_LEN);
    assert!(Nick::new(&max_nick).is_ok());

    let over_nick = "a".repeat(MAX_NICK_LEN + 1);
    assert_eq!(Nick::new(&over_nick), Err(NameError::Nick(over_nick)));

    for invalid_nick in ["", "0start", "-dash", "alice bob", "nick!host", "nick@host"] {
        let res = Nick::new(invalid_nick);
        assert_eq!(res, Err(NameError::Nick(invalid_nick.to_owned())));
        if let Err(err) = res {
            assert!(format!("{err}").contains("not an IRC nick"));
        }
    }
}

#[test]
fn ircv3_tag_escaping_and_wire_roundtrip_preserve_fields() {
    assert_eq!(
        escape_tag_value("a;b c\\d\re\nf"),
        r"a\:b\sc\\d\re\nf"
    );

    let mut tags = BTreeMap::new();
    tags.insert("msgid".to_owned(), "id;42 two\\three\r\nfour".to_owned());
    tags.insert("draft/flag".to_owned(), String::new());

    let line = Line {
        tags,
        prefix: Some("bob!ident@example.net".to_owned()),
        command: "notice".to_owned(),
        params: vec!["#bridge".to_owned(), ":leading colon payload".to_owned()],
    };

    assert_eq!(line.source_nick(), Some("bob"));
    assert_eq!(line.source_user_host(), Some(("ident", "example.net")));
    assert_eq!(line.trailing(), Some(":leading colon payload"));
    assert_eq!(line.tag("msgid"), Some("id;42 two\\three\r\nfour"));
    assert_eq!(line.tag("draft/flag"), Some(""));
    assert_eq!(line.tag("absent"), None);
    assert!(!line.is_numeric());

    let wire = line.to_wire_line();
    assert!(wire.is_ok());
    if let Ok(encoded) = wire {
        assert!(encoded.ends_with("\r\n"));
        let decoded = parse(&encoded);
        assert!(decoded.is_ok());
        if let Ok(parsed) = decoded {
            assert_eq!(parsed.command, "NOTICE");
            assert_eq!(parsed.prefix, line.prefix);
            assert_eq!(parsed.params, line.params);
            assert_eq!(parsed.tags, line.tags);
        }
    }
}

#[test]
fn parse_and_wire_line_report_exact_error_variants() {
    assert_eq!(parse(""), Err(LineError::Empty));
    assert_eq!(parse("   \r\n"), Err(LineError::Empty));
    assert_eq!(parse(":server.example "), Err(LineError::NoCommand));
    assert_eq!(parse("@tag=1 "), Err(LineError::NoCommand));
    assert_eq!(parse("PING a\0b"), Err(LineError::ControlCharacter));
    assert_eq!(parse("PING a\rb\r\n"), Err(LineError::ControlCharacter));

    let prefix = "PRIVMSG #room :";
    let exact_body = "x".repeat(MAX_LINE_BYTES - prefix.len());
    let exact_line = format!("{prefix}{exact_body}\r\n");
    assert!(parse(&exact_line).is_ok());

    let over_body = "x".repeat(MAX_LINE_BYTES - prefix.len() + 1);
    let over_line = format!("{prefix}{over_body}\r\n");
    let over_err = parse(&over_line);
    assert_eq!(over_err, Err(LineError::TooLong(MAX_LINE_BYTES + 1)));
    if let Err(err) = over_err {
        assert!(format!("{err}").contains("over the"));
    }

    let numeric = parse(":irc.example 353 alice = #room :alice bob");
    assert!(numeric.is_ok());
    if let Ok(line) = numeric {
        assert!(line.is_numeric());
        assert_eq!(line.source_nick(), Some("irc.example"));
        assert_eq!(line.source_user_host(), None);
        assert_eq!(line.trailing(), Some("alice bob"));
    }

    let bare_user_host = Line {
        prefix: Some("ident@host.local".to_owned()),
        command: "PING".to_owned(),
        params: vec!["token".to_owned()],
        tags: BTreeMap::new(),
    };
    assert_eq!(bare_user_host.source_nick(), Some("ident"));
    assert_eq!(
        bare_user_host.source_user_host(),
        Some(("ident", "host.local"))
    );
}
