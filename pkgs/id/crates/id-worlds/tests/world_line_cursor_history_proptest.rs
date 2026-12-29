//! Property-based tests for `id_worlds::world_line::parse_line` command
//! grammar, literal-space verb boundaries (#4492), object-discussion verbs
//! (#5873), and hex input normalization.

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

fn non_slash_line() -> impl Strategy<Value = String> {
    "[^/ \t\r\n][^\r\n]{0,40}"
}

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:-]{1,16}"
}

proptest! {
    #[test]
    fn non_empty_non_slash_lines_always_parse_as_chat(
        line in non_slash_line(),
    ) {
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&line), Some(WorldLine::Chat(line)));
    }

    #[test]
    fn bare_verbs_enforce_literal_space_boundary_and_reject_tabs(
        suffix in token_strategy(),
        verb_idx in 0usize..6,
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
        prop_assert_eq!(parse_line(&format!("{verb} {suffix}")), Some(expected.clone()));
        prop_assert_eq!(
            parse_line(&format!("{verb}\t{suffix}")),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
    }

    #[test]
    fn records_documents_document_and_logs_parse_arguments_and_usages(
        prefix in token_strategy(),
        doc_part_a in token_strategy(),
        doc_part_b in token_strategy(),
        seconds in any::<u64>(),
        bad_seconds in "[a-zA-Z]{1,10}",
    ) {
        prop_assert_eq!(parse_line("/records"), Some(WorldLine::Records { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/records   {prefix}  ")),
            Some(WorldLine::Records { prefix: Some(prefix.clone()) })
        );

        prop_assert_eq!(parse_line("/documents"), Some(WorldLine::Documents { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/documents  {prefix} ")),
            Some(WorldLine::Documents { prefix: Some(prefix) })
        );

        prop_assert_eq!(
            parse_line("/document"),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        prop_assert_eq!(
            parse_line("/document   "),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        let spaced_doc = format!("{doc_part_a} {doc_part_b}");
        prop_assert_eq!(
            parse_line(&format!("/document  {spaced_doc}  ")),
            Some(WorldLine::Document(spaced_doc))
        );

        prop_assert_eq!(parse_line("/logs"), Some(WorldLine::Logs { seconds: None }));
        prop_assert_eq!(
            parse_line(&format!("/logs  {seconds} ")),
            Some(WorldLine::Logs { seconds: Some(seconds) })
        );
        prop_assert_eq!(
            parse_line(&format!("/logs {bad_seconds}")),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );
    }

    #[test]
    fn object_discussion_verbs_parse_relations_confirm_talk_and_resolve(
        target in "[a-z0-9:/._-]{2,16}",
        thread in "[a-z0-9._-]{2,16}",
        proposal in any::<u64>(),
        rel_idx in 0usize..4,
        non_rel in "[a-z]{3,8}",
    ) {
        let relations = ["about", "anchored-to-part", "derived-from", "talk-for"];
        let rel = relations[rel_idx];

        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
        prop_assert_eq!(
            parse_line("/anchor confirm"),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );

        if target != "list" && target != "confirm" {
            prop_assert_eq!(
                parse_line(&format!("/anchor {target} {rel}")),
                Some(WorldLine::Anchor {
                    target: target.clone(),
                    relation: Some(rel.to_owned()),
                })
            );
            if !relations.contains(&non_rel.as_str()) {
                let full_target = format!("{target} {non_rel}");
                prop_assert_eq!(
                    parse_line(&format!("/anchor {full_target}")),
                    Some(WorldLine::Anchor {
                        target: full_target,
                        relation: None,
                    })
                );
            }
        }

        prop_assert_eq!(
            parse_line(&format!("/anchors {target}")),
            Some(WorldLine::Anchors { target: target.clone() })
        );
        prop_assert_eq!(
            parse_line(&format!("/talk {target}")),
            Some(WorldLine::Talk { target: target.clone() })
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
    fn input_hex_normalizes_even_hex_and_rejects_odd_or_non_hex(
        bytes in prop::collection::vec(any::<u8>(), 1..24),
        uppercase in any::<bool>(),
        odd_nibble in "[0-9a-fA-F]",
    ) {
        let mut hex = String::with_capacity(bytes.len() * 2);
        for b in &bytes {
            if uppercase {
                hex.push_str(&format!("{b:02X}"));
            } else {
                hex.push_str(&format!("{b:02x}"));
            }
        }
        prop_assert_eq!(
            parse_line(&format!("/input  {hex} ")),
            Some(WorldLine::Input(hex.to_ascii_lowercase()))
        );

        let odd = format!("{hex}{odd_nibble}");
        prop_assert_eq!(
            parse_line(&format!("/input {odd}")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
        prop_assert_eq!(
            parse_line("/input zz"),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }
}
