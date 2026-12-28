//! Property-based audit tests for `id_worlds::world_line` (`parse_line`, `WorldLine`).
//!
//! Covers total parsing over arbitrary UTF-8, ASCII-space vs tab verb boundaries,
//! optional/required argument parsing, `/anchor` relation and proposal rules,
//! `/resolve <thread> [into <target>]` splitting, and `/input <hex>` validation (Refs #20785).

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

fn arb_non_empty_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_space_pad() -> impl Strategy<Value = String> {
    " {1,4}"
}

fn arb_hex_pairs() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('0'),
            Just('1'),
            Just('9'),
            Just('a'),
            Just('f'),
            Just('A'),
            Just('F')
        ],
        1..32,
    )
    .prop_map(|chars| {
        let mut out = String::with_capacity(chars.len() * 2);
        for ch in chars {
            out.push(ch);
            out.push(ch);
        }
        out
    })
}

proptest! {
    #[test]
    fn parse_line_total_and_non_slash_is_chat(line in ".*") {
        let parsed = parse_line(&line);
        if line.is_empty() {
            prop_assert_eq!(parsed, None);
        } else if !line.starts_with('/') {
            prop_assert_eq!(parsed, Some(WorldLine::Chat(line)));
        } else {
            prop_assert!(parsed.is_some());
        }
    }

    #[test]
    fn bare_verbs_accept_space_boundary_and_reject_tab_boundary(
        verb_idx in 0usize..6,
        pad in arb_space_pad(),
        trailing in arb_non_empty_token(),
    ) {
        let verbs = [
            ("/help", WorldLine::Help),
            ("/quit", WorldLine::Quit),
            ("/stats", WorldLine::Stats),
            ("/caps", WorldLine::Caps),
            ("/queue", WorldLine::Queue),
            ("/flush", WorldLine::Flush),
        ];
        let (verb, expected) = &verbs[verb_idx];

        prop_assert_eq!(parse_line(verb), Some(expected.clone()));
        let spaced = format!("{verb}{pad}{trailing}");
        prop_assert_eq!(parse_line(&spaced), Some(expected.clone()));

        let tabbed = format!("{verb}\t{trailing}");
        prop_assert_eq!(
            parse_line(&tabbed),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
    }

    #[test]
    fn prefix_document_and_logs_verbs_parse_consistently(
        pad in arb_space_pad(),
        token in arb_non_empty_token(),
        seconds in any::<u64>(),
    ) {
        prop_assert_eq!(parse_line("/records"), Some(WorldLine::Records { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/records{pad}{token}")),
            Some(WorldLine::Records { prefix: Some(token.clone()) })
        );

        prop_assert_eq!(parse_line("/documents"), Some(WorldLine::Documents { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/documents{pad}{token}")),
            Some(WorldLine::Documents { prefix: Some(token.clone()) })
        );

        prop_assert_eq!(
            parse_line("/document"),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/document{pad}")),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/document{pad}{token}")),
            Some(WorldLine::Document(token.clone()))
        );

        prop_assert_eq!(parse_line("/logs"), Some(WorldLine::Logs { seconds: None }));
        prop_assert_eq!(
            parse_line(&format!("/logs{pad}{seconds}")),
            Some(WorldLine::Logs { seconds: Some(seconds) })
        );
        prop_assert_eq!(
            parse_line(&format!("/logs{pad}not-a-number-{token}")),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );
    }

    #[test]
    fn anchor_and_anchors_verbs_handle_relations_and_proposals(
        pad in arb_space_pad(),
        target in "[a-zA-Z0-9._-]{2,20}",
        proposal in any::<u64>(),
        rel_idx in 0usize..4,
    ) {
        let relations = ["about", "anchored-to-part", "derived-from", "talk-for"];
        let rel = relations[rel_idx];

        prop_assert_eq!(
            parse_line("/anchors"),
            Some(WorldLine::Message("usage: /anchors <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchors{pad}{target}")),
            Some(WorldLine::Anchors { target: target.clone() })
        );

        prop_assert_eq!(parse_line(&format!("/anchor{pad}list")), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/anchor{pad}confirm")),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor{pad}confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor{pad}confirm nope")),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );

        prop_assert_eq!(
            parse_line(&format!("/anchor{pad}{target} {rel}")),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(rel.to_owned()),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor{pad}{target} other-word")),
            Some(WorldLine::Anchor {
                target: format!("{target} other-word"),
                relation: None,
            })
        );
    }

    #[test]
    fn talk_and_resolve_verbs_preserve_trimmed_arguments(
        pad in arb_space_pad(),
        thread in "[a-zA-Z0-9_-]{1,20}",
        target in "[a-zA-Z0-9_-]{1,20}",
    ) {
        prop_assert_eq!(
            parse_line("/talk"),
            Some(WorldLine::Message("usage: /talk <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/talk{pad}{target}")),
            Some(WorldLine::Talk { target: target.clone() })
        );

        prop_assert_eq!(
            parse_line("/resolve"),
            Some(WorldLine::Message("usage: /resolve <thread> [into <target>]".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve{pad}{thread}")),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: None,
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve{pad}{thread} into {target}")),
            Some(WorldLine::Resolve {
                thread,
                into: Some(target),
            })
        );
    }

    #[test]
    fn input_verb_accepts_even_hex_lowercase_and_rejects_odd_or_non_hex(
        pad in arb_space_pad(),
        hex in arb_hex_pairs(),
        bad_suffix in "[g-zG-Z]{1,4}",
    ) {
        prop_assert_eq!(
            parse_line("/input"),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/input{pad}{hex}")),
            Some(WorldLine::Input(hex.to_ascii_lowercase()))
        );
        // Odd length must be rejected.
        let odd_hex = format!("{hex}a");
        prop_assert_eq!(
            parse_line(&format!("/input{pad}{odd_hex}")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
        // Non-hex characters must be rejected.
        let non_hex = format!("{hex}{bad_suffix}");
        prop_assert_eq!(
            parse_line(&format!("/input{pad}{non_hex}")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }
}
