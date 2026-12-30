//! Property-based tests for `id_worlds::world_line` grammar, ASCII space
//! verb-boundary rules, object-discussion verbs, and hex input parsing
//! (Refs #20785).

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

fn arb_non_slash_text() -> impl Strategy<Value = String> {
    "[^/\\r\\n][^\\r\\n]{0,48}"
}

fn arb_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,20}"
}

fn arb_relation() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("about"),
        Just("anchored-to-part"),
        Just("derived-from"),
        Just("talk-for"),
    ]
}

proptest! {
    #[test]
    fn empty_and_non_slash_lines_parse_as_none_or_chat(text in arb_non_slash_text()) {
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&text), Some(WorldLine::Chat(text)));
    }

    #[test]
    fn bare_verbs_accept_space_boundary_and_reject_tab_boundary(suffix in arb_token()) {
        let cases = [
            ("/help", WorldLine::Help),
            ("/quit", WorldLine::Quit),
            ("/stats", WorldLine::Stats),
            ("/caps", WorldLine::Caps),
            ("/queue", WorldLine::Queue),
            ("/flush", WorldLine::Flush),
        ];
        for (verb, expected) in cases {
            prop_assert_eq!(parse_line(verb), Some(expected.clone()));
            let spaced = format!("{verb} {suffix}");
            prop_assert_eq!(parse_line(&spaced), Some(expected));
            let tabbed = format!("{verb}\t{suffix}");
            prop_assert_eq!(
                parse_line(&tabbed),
                Some(WorldLine::Message("unknown command; type /help".to_owned()))
            );
        }
    }

    #[test]
    fn prefix_document_logs_and_discussion_verbs_parse_exact_payloads(
        prefix in arb_token(),
        seconds in any::<u64>(),
        proposal in any::<u64>(),
        thread in arb_token(),
        target in arb_token(),
        relation in arb_relation(),
        pad_spaces in 1usize..=4,
    ) {
        let pad = " ".repeat(pad_spaces);

        prop_assert_eq!(parse_line("/records"), Some(WorldLine::Records { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/records{pad}{prefix}")),
            Some(WorldLine::Records {
                prefix: Some(prefix.clone())
            })
        );

        prop_assert_eq!(parse_line("/documents"), Some(WorldLine::Documents { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/documents{pad}{prefix}")),
            Some(WorldLine::Documents {
                prefix: Some(prefix.clone())
            })
        );

        prop_assert_eq!(
            parse_line(&format!("/document{pad}{prefix}")),
            Some(WorldLine::Document(prefix.clone()))
        );
        prop_assert!(matches!(parse_line("/document"), Some(WorldLine::Message(_))));

        prop_assert_eq!(parse_line("/logs"), Some(WorldLine::Logs { seconds: None }));
        prop_assert_eq!(
            parse_line(&format!("/logs{pad}{seconds}")),
            Some(WorldLine::Logs {
                seconds: Some(seconds)
            })
        );

        prop_assert_eq!(
            parse_line(&format!("/talk{pad}{target}")),
            Some(WorldLine::Talk {
                target: target.clone()
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchors{pad}{target}")),
            Some(WorldLine::Anchors {
                target: target.clone()
            })
        );
        prop_assert_eq!(parse_line(&format!("/anchor{pad}list")), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/anchor{pad}confirm{pad}{proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor{pad}{target} {relation}")),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(relation.to_owned()),
            })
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
    fn input_verb_normalizes_even_hex_and_rejects_odd_or_invalid_hex(
        even_hex in "([0-9a-fA-F]{2}){1,16}",
        odd_tail in "[0-9a-fA-F]",
    ) {
        let valid_line = format!("/input {even_hex}");
        prop_assert_eq!(
            parse_line(&valid_line),
            Some(WorldLine::Input(even_hex.to_ascii_lowercase()))
        );

        let odd_line = format!("/input {even_hex}{odd_tail}");
        prop_assert_eq!(
            parse_line(&odd_line),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );

        let non_hex_line = format!("/input {even_hex}zz");
        prop_assert_eq!(
            parse_line(&non_hex_line),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }
}
