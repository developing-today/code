//! Property-based edge-case tests for [`id_worlds::world_line`].

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

fn token_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[A-Za-z0-9._:/-]{1,24}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("tok".to_owned()).boxed())
}

fn plain_chat_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[A-Za-z0-9][A-Za-z0-9 _.,!?-]{0,40}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("hello".to_owned()).boxed())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn parse_line_empty_chat_and_unknown_slash_commands(
        chat in plain_chat_strategy(),
        unknown_verb in "[a-z]{1,12}",
    ) {
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&chat), Some(WorldLine::Chat(chat.clone())));

        let known = [
            "help", "quit", "stats", "caps", "queue", "flush", "records", "documents",
            "document", "logs", "anchors", "anchor", "talk", "resolve", "input",
        ];
        if !known.contains(&unknown_verb.as_str()) {
            let cmd = format!("/{unknown_verb}");
            prop_assert_eq!(
                parse_line(&cmd),
                Some(WorldLine::Message("unknown command; type /help".to_owned()))
            );
        }
    }

    #[test]
    fn parse_line_bare_verbs_and_tab_boundary_rejection(
        arg in token_strategy(),
        idx in 0usize..6usize,
    ) {
        let cases: [(&str, WorldLine); 6] = [
            ("/help", WorldLine::Help),
            ("/quit", WorldLine::Quit),
            ("/stats", WorldLine::Stats),
            ("/caps", WorldLine::Caps),
            ("/queue", WorldLine::Queue),
            ("/flush", WorldLine::Flush),
        ];
        let (verb, expected) = &cases[idx];
        prop_assert_eq!(parse_line(verb), Some(expected.clone()));

        let with_space = format!("{verb} {arg}");
        prop_assert_eq!(parse_line(&with_space), Some(expected.clone()));

        let with_tab = format!("{verb}	{arg}");
        prop_assert_eq!(
            parse_line(&with_tab),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
    }

    #[test]
    fn parse_line_records_documents_document_and_logs_parsing(
        prefix in token_strategy(),
        seconds in any::<u64>(),
        bad_secs in "[a-z]{1,8}",
    ) {
        prop_assert_eq!(parse_line("/records"), Some(WorldLine::Records { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/records   {prefix}  ")),
            Some(WorldLine::Records {
                prefix: Some(prefix.clone()),
            })
        );

        prop_assert_eq!(parse_line("/documents"), Some(WorldLine::Documents { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/documents  {prefix}")),
            Some(WorldLine::Documents {
                prefix: Some(prefix.clone()),
            })
        );

        prop_assert_eq!(
            parse_line("/document"),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/document   {prefix}  ")),
            Some(WorldLine::Document(prefix))
        );

        prop_assert_eq!(parse_line("/logs"), Some(WorldLine::Logs { seconds: None }));
        prop_assert_eq!(
            parse_line(&format!("/logs {seconds}")),
            Some(WorldLine::Logs {
                seconds: Some(seconds),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/logs {bad_secs}")),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );
    }

    #[test]
    fn parse_line_anchor_relations_confirm_list_talk_and_resolve(
        target in "[a-z0-9_-]{1,16}",
        thread in "[a-z0-9_-]{1,16}",
        proposal in any::<u64>(),
        rel_idx in 0usize..4usize,
    ) {
        let relations = ["about", "anchored-to-part", "derived-from", "talk-for"];
        let rel = relations[rel_idx];

        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor {target} {rel}")),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(rel.to_owned()),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchors {target}")),
            Some(WorldLine::Anchors {
                target: target.clone(),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/talk {target}")),
            Some(WorldLine::Talk {
                target: target.clone(),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve {thread}")),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: None,
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve {thread} into {target}")),
            Some(WorldLine::Resolve {
                thread,
                into: Some(target),
            })
        );
    }

    #[test]
    fn parse_line_input_hex_normalizes_lowercase_and_rejects_odd_or_non_hex(
        even_hex in "([0-9a-fA-F]{2}){1,16}",
        odd_digit in "[0-9a-fA-F]",
        bad_char in "[g-zG-Z]",
    ) {
        prop_assert_eq!(
            parse_line("/input"),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/input  {even_hex}  ")),
            Some(WorldLine::Input(even_hex.to_ascii_lowercase()))
        );
        prop_assert_eq!(
            parse_line(&format!("/input {even_hex}{odd_digit}")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/input {even_hex}{bad_char}0")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }
}
