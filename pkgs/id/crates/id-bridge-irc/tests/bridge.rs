//! The irc bridge core: declaration, operator config, import, reply
//! links, quota exhaustion, and posting (#18845 slice 3).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bridge_irc::bridge::{
    Author, BRIDGE_HOLDER, Bridge, BridgeDeclaration, DeclarationError, Ignored, Import,
    ImportError, MAX_POST_TEXT_BYTES, MESSAGE_KIND, OperatorConfig, OperatorConfigError,
    PostRefusal, REPLY_KIND, ReplyOutcome,
};
use id_bridge_irc::line::{self, Channel, LineError};
use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationLedger, CreationRights,
    SourceEvent,
};

const APP_TOML: &str = r##"
[app]
id = "irc"

[bridge]
namespace = "irc/bridged"
kinds = ["irc-message", "irc-reply"]
quota = 4
channels = ["#ID-dev", "&ops"]
capture_ttl_seconds = 600
"##;

const OPERATOR: &str = r#"
network = "example-net"
speaks_as = "id-bridge"

[identities]
Alice = "player:alice"
"#;

fn declaration() -> BridgeDeclaration {
    BridgeDeclaration::from_app_toml(APP_TOML).unwrap().unwrap()
}

fn bridge() -> Bridge {
    Bridge::new(declaration(), OperatorConfig::from_toml(OPERATOR).unwrap())
}

fn cap() -> CreationCap {
    CreationCap::issue(declaration().grant(10_000, 1)).unwrap()
}

fn filed(import: Import) -> (id_bridge_irc::bridge::BridgedMessage, Option<ReplyOutcome>) {
    match import {
        Import::Filed { message, reply } => (*message, reply.map(|reply| *reply)),
        Import::Ignored(why) => panic!("expected a filed message, got {why:?}"),
    }
}

#[test]
fn declaration_parses_and_grants_both_kinds() {
    let decl = declaration();
    assert_eq!(decl.namespace.as_str(), "irc/bridged");
    assert_eq!(decl.rights, CreationRights::ALL);
    assert_eq!(decl.quota, 4);
    assert!(decl.channels.contains(&Channel::new("#id-dev").unwrap()));
    assert!(decl.channels.contains(&Channel::new("&OPS").unwrap()));
    let cap = cap();
    assert_eq!(cap.holder, BRIDGE_HOLDER);
    assert!(decl.admits(&cap));
}

#[test]
fn app_without_bridge_table_declares_nothing() {
    assert_eq!(
        BridgeDeclaration::from_app_toml("[app]\nid = \"irc\"\n").unwrap(),
        None
    );
}

#[test]
fn bad_declarations_are_refused() {
    let with = |body: &str| BridgeDeclaration::from_app_toml(&format!("[bridge]\n{body}"));
    let base = |kinds: &str, quota: u64, channels: &str, ttl: u64| {
        format!(
            "namespace = \"irc/bridged\"\nkinds = {kinds}\nquota = {quota}\nchannels = {channels}\ncapture_ttl_seconds = {ttl}\n"
        )
    };
    assert_eq!(
        with(&base("[]", 1, "[\"#a\"]", 1)),
        Err(DeclarationError::NoKinds)
    );
    assert_eq!(
        with(&base("[\"gemini-page\"]", 1, "[\"#a\"]", 1)),
        Err(DeclarationError::UnknownKind("gemini-page".into()))
    );
    assert_eq!(
        with(&base("[\"irc-message\"]", 0, "[\"#a\"]", 1)),
        Err(DeclarationError::ZeroQuota)
    );
    assert_eq!(
        with(&base("[\"irc-message\"]", 1, "[]", 1)),
        Err(DeclarationError::NoChannels)
    );
    assert!(matches!(
        with(&base("[\"irc-message\"]", 1, "[\"nohash\"]", 1)),
        Err(DeclarationError::Channel(_))
    ));
    assert_eq!(
        with(&base("[\"irc-message\"]", 1, "[\"#a\"]", 0)),
        Err(DeclarationError::ZeroTtl)
    );
    assert!(matches!(
        with(&format!(
            "{}server = \"irc.example\"\n",
            base("[\"irc-message\"]", 1, "[\"#a\"]", 1)
        )),
        Err(DeclarationError::Toml(_))
    ));
}

#[test]
fn message_only_declaration_grants_objects_only() {
    let decl = BridgeDeclaration::from_app_toml(
        "[bridge]\nnamespace = \"irc/b\"\nkinds = [\"irc-message\"]\nquota = 1\nchannels = [\"#a\"]\ncapture_ttl_seconds = 1\n",
    )
    .unwrap()
    .unwrap();
    assert_eq!(decl.rights, CreationRights::OBJECTS);
}

#[test]
fn operator_config_parses_and_refuses_bad_values() {
    let op = OperatorConfig::from_toml(OPERATOR).unwrap();
    assert_eq!(op.network, "example-net");
    assert_eq!(op.speaks_as.as_str(), "id-bridge");
    assert_eq!(op.identities.len(), 1);

    assert!(matches!(
        OperatorConfig::from_toml("network = \"a b\"\nspeaks_as = \"x\"\n"),
        Err(OperatorConfigError::Network(_))
    ));
    assert!(matches!(
        OperatorConfig::from_toml("network = \"n\"\nspeaks_as = \"9bad\"\n"),
        Err(OperatorConfigError::Nick(_))
    ));
    assert!(matches!(
        OperatorConfig::from_toml(
            "network = \"n\"\nspeaks_as = \"x\"\n[identities]\nbob = \" \"\n"
        ),
        Err(OperatorConfigError::EmptyPrincipal(_))
    ));
    assert!(matches!(
        OperatorConfig::from_toml(
            "network = \"n\"\nspeaks_as = \"x\"\n[identities]\n\"bob[\" = \"p:1\"\n\"BOB{\" = \"p:2\"\n"
        ),
        Err(OperatorConfigError::DuplicateNick(_))
    ));
    assert!(matches!(
        OperatorConfig::from_toml("network = \"n\"\nspeaks_as = \"x\"\npassword = \"p\"\n"),
        Err(OperatorConfigError::Toml(_))
    ));
}

#[test]
fn channel_message_is_imported_with_provenance() {
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    let (message, reply) = filed(
        bridge
            .import(
                &cap,
                &mut ledger,
                "@msgid=abc123;time=2026-12-03T00:00:00Z :alice!a@host PRIVMSG #id-DEV :hello world\r\n",
                100,
            )
            .unwrap(),
    );
    assert_eq!(reply, None);
    assert_eq!(message.text, "hello world");
    assert_eq!(message.message_id, "abc123");
    assert_eq!(message.channel, Channel::new("#id-dev").unwrap());
    assert_eq!(
        message.author,
        Author::Mapped {
            principal: "player:alice".into(),
            nick: "alice".into()
        }
    );
    assert_eq!(message.retain_until, 700);
    assert!(!message.action && !message.notice);
    assert_eq!(message.provenance.kind.as_str(), MESSAGE_KIND);
    assert_eq!(message.provenance.act, CreationAct::Object);
    assert_eq!(message.provenance.holder, BRIDGE_HOLDER);
    assert_eq!(message.provenance.sequence, 1);
    assert_eq!(
        message.provenance.source,
        SourceEvent::Bridge {
            network: "example-net".into(),
            message_id: "abc123".into()
        }
    );
    assert_eq!(message.citation, message.provenance.digest());
    assert_eq!(bridge.citation_of("abc123"), Some(message.citation));
    assert_eq!(ledger.used(&cap.grant), 1);
}

#[test]
fn unmapped_nick_is_an_external_author_and_gets_a_derived_id() {
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    let line = ":mallory!m@h NOTICE &ops :\u{1}ACTION waves\u{1}";
    let (first, _) = filed(bridge.import(&cap, &mut ledger, line, 5).unwrap());
    assert_eq!(
        first.author,
        Author::External {
            network: "example-net".into(),
            nick: "mallory".into()
        }
    );
    assert!(first.action && first.notice);
    assert_eq!(first.text, "waves");
    assert!(first.message_id.starts_with("derived:"));

    // The same words at another instant are another message.
    let (second, _) = filed(bridge.import(&cap, &mut ledger, line, 6).unwrap());
    assert_ne!(first.message_id, second.message_id);
}

#[test]
fn same_second_action_and_ordinary_message_get_distinct_derived_ids() {
    // Regression (#22314): at the same second, an ordinary message and
    // a CTCP ACTION with the same words hashed identically under v1,
    // and the second import overwrote the first citation lookup.
    // Oracle: distinct accepted source events retain distinct
    // identities and their original citation associations.
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    let (first, _) = filed(
        bridge
            .import(&cap, &mut ledger, ":alice!a@h PRIVMSG #id-dev :waves", 5)
            .unwrap(),
    );
    let (second, _) = filed(
        bridge
            .import(
                &cap,
                &mut ledger,
                ":alice!a@h PRIVMSG #id-dev :\u{1}ACTION waves\u{1}",
                5,
            )
            .unwrap(),
    );
    assert!(first.message_id.starts_with("derived:"));
    assert!(second.message_id.starts_with("derived:"));
    assert_ne!(first.message_id, second.message_id);
    assert_eq!(bridge.citation_of(&first.message_id), Some(first.citation));
    assert_eq!(
        bridge.citation_of(&second.message_id),
        Some(second.citation)
    );
}

#[test]
fn same_second_privmsg_and_notice_get_distinct_derived_ids() {
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    let (first, _) = filed(
        bridge
            .import(&cap, &mut ledger, ":alice!a@h PRIVMSG #id-dev :waves", 5)
            .unwrap(),
    );
    let (second, _) = filed(
        bridge
            .import(&cap, &mut ledger, ":alice!a@h NOTICE #id-dev :waves", 5)
            .unwrap(),
    );
    assert_ne!(first.message_id, second.message_id);
    assert_eq!(bridge.citation_of(&first.message_id), Some(first.citation));
    assert_eq!(
        bridge.citation_of(&second.message_id),
        Some(second.citation)
    );
}

#[test]
fn repeated_identical_messages_in_one_second_get_distinct_derived_ids() {
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    let line = ":alice!a@h PRIVMSG #id-dev :waves";
    let (first, _) = filed(bridge.import(&cap, &mut ledger, line, 5).unwrap());
    let (second, _) = filed(bridge.import(&cap, &mut ledger, line, 5).unwrap());
    assert_ne!(first.message_id, second.message_id);
    assert_eq!(bridge.citation_of(&first.message_id), Some(first.citation));
    assert_eq!(
        bridge.citation_of(&second.message_id),
        Some(second.citation)
    );
}

#[test]
fn a_msgid_tag_cannot_pose_as_a_derived_id() {
    let mut bridge = bridge();
    let mut ledger = CreationLedger::new();
    let (message, _) = filed(
        bridge
            .import(
                &cap(),
                &mut ledger,
                "@msgid=derived:00 :bob!b@h PRIVMSG #id-dev :hi",
                1,
            )
            .unwrap(),
    );
    assert_ne!(message.message_id, "derived:00");
    assert_eq!(message.message_id.len(), "derived:".len() + 64);
}

#[test]
fn lines_outside_the_source_set_are_ignored_without_quota() {
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    let cases = [
        (
            ":a!a@h PRIVMSG #other :hi",
            Ignored::UndeclaredChannel("#other".into()),
        ),
        (":a!a@h PRIVMSG id-bridge :hi", Ignored::NotAChannel),
        (":a!a@h JOIN #id-dev", Ignored::NotAMessage("JOIN".into())),
        (
            ":server 001 id-bridge :welcome",
            Ignored::NotAMessage("001".into()),
        ),
        ("PRIVMSG #id-dev :no prefix", Ignored::NoSender),
        (":ID-Bridge!b@h PRIVMSG #id-dev :echo", Ignored::OwnEcho),
        (":a!a@h PRIVMSG #id-dev :\u{1}VERSION\u{1}", Ignored::Ctcp),
        (":a!a@h PRIVMSG #id-dev :   ", Ignored::EmptyText),
        (":a!a@h PRIVMSG #id-dev", Ignored::Malformed),
    ];
    for (raw, want) in cases {
        assert_eq!(
            bridge.import(&cap, &mut ledger, raw, 1).unwrap(),
            Import::Ignored(want),
            "{raw}"
        );
    }
    assert_eq!(ledger.used(&cap.grant), 0);
}

#[test]
fn reply_to_a_posted_message_links_to_its_object() {
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    let carried = [7_u8; 32];
    let out = bridge
        .post(&Channel::new("#id-dev").unwrap(), "world event", carried)
        .unwrap();
    assert_eq!(out.carries, carried);
    bridge.record_posted("posted-1", carried);

    let (message, reply) = filed(
        bridge
            .import(
                &cap,
                &mut ledger,
                "@msgid=r1;+draft/reply=posted-1 :bob!b@h PRIVMSG #id-dev :nice",
                9,
            )
            .unwrap(),
    );
    let Some(ReplyOutcome::Linked(link)) = reply else {
        panic!("expected a reply link, got {reply:?}");
    };
    assert_eq!(link.target, carried);
    assert_eq!(link.provenance.kind.as_str(), REPLY_KIND);
    assert_eq!(link.provenance.act, CreationAct::Link);
    assert_eq!(link.provenance.sequence, 2);
    assert_eq!(link.citation, link.provenance.digest());
    assert_ne!(link.citation, message.citation);

    // A reply to the imported message links to that message's object.
    let (_, reply) = filed(
        bridge
            .import(
                &cap,
                &mut ledger,
                "@+reply=r1 :carol!c@h PRIVMSG #id-dev :+1",
                10,
            )
            .unwrap(),
    );
    let Some(ReplyOutcome::Linked(link)) = reply else {
        panic!("expected a reply link, got {reply:?}");
    };
    assert_eq!(link.target, message.citation);
}

#[test]
fn reply_to_an_unknown_message_is_a_plain_message() {
    let mut bridge = bridge();
    let mut ledger = CreationLedger::new();
    let (_, reply) = filed(
        bridge
            .import(
                &cap(),
                &mut ledger,
                "@+draft/reply=nope :bob!b@h PRIVMSG #id-dev :x",
                1,
            )
            .unwrap(),
    );
    assert_eq!(reply, None);
}

#[test]
fn spent_quota_is_a_visible_event() {
    let mut bridge = bridge();
    let cap = cap();
    let mut ledger = CreationLedger::new();
    bridge.record_posted("p", [1; 32]);
    // Object 1, object 2 with its reply link 3, then object 4: the quota
    // of 4 is spent.
    filed(
        bridge
            .import(&cap, &mut ledger, ":a!a@h PRIVMSG #id-dev :one", 1)
            .unwrap(),
    );
    filed(
        bridge
            .import(
                &cap,
                &mut ledger,
                "@+reply=p :a!a@h PRIVMSG #id-dev :two",
                2,
            )
            .unwrap(),
    );
    filed(
        bridge
            .import(&cap, &mut ledger, ":a!a@h PRIVMSG #id-dev :three", 3)
            .unwrap(),
    );
    let err = bridge
        .import(&cap, &mut ledger, ":a!a@h PRIVMSG #id-dev :four", 5)
        .unwrap_err();
    let event = err.quota_exhausted().expect("quota event");
    assert_eq!((event.quota, event.used, event.at), (4, 4, 5));
    assert_eq!(ledger.exhaustion_events().len(), 1);

    // An ignored line still draws nothing and is not an error.
    assert!(matches!(
        bridge
            .import(&cap, &mut ledger, ":a!a@h PRIVMSG #other :x", 6)
            .unwrap(),
        Import::Ignored(_)
    ));
}

#[test]
fn reply_link_refused_by_quota_keeps_the_message() {
    let mut bridge = bridge();
    let narrow = cap()
        .attenuate(&Attenuation {
            quota: Some(1),
            ..Attenuation::default()
        })
        .unwrap();
    let mut ledger = CreationLedger::new();
    bridge.record_posted("p", [1; 32]);
    let (message, reply) = filed(
        bridge
            .import(
                &narrow,
                &mut ledger,
                "@+reply=p :a!a@h PRIVMSG #id-dev :two",
                2,
            )
            .unwrap(),
    );
    assert_eq!(message.provenance.sequence, 1);
    assert!(matches!(
        reply,
        Some(ReplyOutcome::Refused(CreationDenial::QuotaExhausted(_)))
    ));
}

#[test]
fn caps_outside_the_declaration_or_expired_are_refused() {
    let mut bridge = bridge();
    let mut ledger = CreationLedger::new();
    let mut grant = declaration().grant(10_000, 2);
    grant.holder = "gemini-viewer".into();
    let foreign = CreationCap::issue(grant).unwrap();
    assert_eq!(
        bridge.import(&foreign, &mut ledger, ":a!a@h PRIVMSG #id-dev :x", 1),
        Err(ImportError::CapOutsideDeclaration)
    );

    let mut grant = declaration().grant(10_000, 3);
    grant.quota = 99;
    let wider = CreationCap::issue(grant).unwrap();
    assert_eq!(
        bridge.import(&wider, &mut ledger, ":a!a@h PRIVMSG #id-dev :x", 1),
        Err(ImportError::CapOutsideDeclaration)
    );

    let expired = CreationCap::issue(declaration().grant(50, 4)).unwrap();
    assert!(matches!(
        bridge.import(&expired, &mut ledger, ":a!a@h PRIVMSG #id-dev :x", 50),
        Err(ImportError::Refused(CreationDenial::Expired { .. }))
    ));
}

#[test]
fn messages_only_cap_imports_replies_without_links() {
    let mut bridge = bridge();
    let narrow = cap()
        .attenuate(&Attenuation {
            rights: Some(CreationRights::OBJECTS),
            ..Attenuation::default()
        })
        .unwrap();
    let mut ledger = CreationLedger::new();
    bridge.record_posted("p", [1; 32]);
    let (_, reply) = filed(
        bridge
            .import(
                &narrow,
                &mut ledger,
                "@+reply=p :a!a@h PRIVMSG #id-dev :x",
                1,
            )
            .unwrap(),
    );
    assert!(matches!(
        reply,
        Some(ReplyOutcome::Refused(CreationDenial::ActNotGranted(
            CreationAct::Link
        )))
    ));
    assert_eq!(ledger.used(&narrow.grant), 1);
}

#[test]
fn bad_lines_are_errors() {
    let mut bridge = bridge();
    let mut ledger = CreationLedger::new();
    assert_eq!(
        bridge.import(&cap(), &mut ledger, "\r\n", 1),
        Err(ImportError::Line(LineError::Empty))
    );
    assert_eq!(
        bridge.import(&cap(), &mut ledger, "PRIVMSG #a :x\0y", 1),
        Err(ImportError::Line(LineError::ControlCharacter))
    );
    let long = format!(":a!a@h PRIVMSG #id-dev :{}", "x".repeat(5000));
    assert_eq!(
        bridge.import(&cap(), &mut ledger, &long, 1),
        Err(ImportError::TextTooLong(5000))
    );
}

#[test]
fn posts_stay_in_the_source_set_and_on_one_line() {
    let bridge = bridge();
    let chan = Channel::new("#ID-DEV").unwrap();
    let out = bridge
        .post(&chan, "first\r\nsecond\n\nthird", [0; 32])
        .unwrap();
    assert_eq!(out.line, "PRIVMSG #id-dev :first second third");
    assert!(!out.truncated);

    let long = "é".repeat(300);
    let out = bridge.post(&chan, &long, [0; 32]).unwrap();
    assert!(out.truncated);
    let body = out.line.strip_prefix("PRIVMSG #id-dev :").unwrap();
    assert!(body.len() <= MAX_POST_TEXT_BYTES);
    assert_eq!(body.len() % 2, 0);

    assert_eq!(
        bridge.post(&Channel::new("#elsewhere").unwrap(), "x", [0; 32]),
        Err(PostRefusal::UndeclaredChannel(
            Channel::new("#elsewhere").unwrap()
        ))
    );
    assert_eq!(
        bridge.post(&chan, "\r\n \n", [0; 32]),
        Err(PostRefusal::EmptyText)
    );
    assert_eq!(
        bridge.post(&chan, "a\0b", [0; 32]),
        Err(PostRefusal::NulByte)
    );
}

#[test]
fn line_parser_reads_tags_prefix_and_params() {
    let parsed = line::parse("@a=1\\s2\\:3;b :nick!u@h privmsg #c  :trailing text\r\n").unwrap();
    assert_eq!(parsed.tags.get("a").map(String::as_str), Some("1 2;3"));
    assert_eq!(parsed.tags.get("b").map(String::as_str), Some(""));
    assert_eq!(parsed.source_nick(), Some("nick"));
    assert_eq!(parsed.command, "PRIVMSG");
    assert_eq!(
        parsed.params,
        vec!["#c".to_owned(), "trailing text".to_owned()]
    );

    assert_eq!(line::parse("@a=1 :x"), Err(LineError::NoCommand));
    assert_eq!(line::fold("Nick[]\\~"), "nick{}|^");
}

#[test]
fn checked_in_irc_manifest_declares_a_valid_bridge() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/irc/app.toml");
    let source = std::fs::read_to_string(path).unwrap();
    let decl = BridgeDeclaration::from_app_toml(&source).unwrap().unwrap();
    assert_eq!(decl.namespace.as_str(), "irc/messages");
    assert!(decl.channels.contains(&Channel::new("#id").unwrap()));
    assert!(decl.capture_ttl_seconds > 0);
}
