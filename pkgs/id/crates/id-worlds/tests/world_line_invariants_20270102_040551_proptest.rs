//! Property-based invariants for `id_worlds::world_line` (Wave 216).
//!
//! Exercises total panic-freedom, bare-verb ASCII-space vs tab boundary rules,
//! prefix trimming for `/records` and `/documents`, required-argument usage
//! errors for `/document`, `/talk`, `/anchors`, `u64` parsing for `/logs` and
//! `/anchor confirm`, relation splitting for `/anchor`, `into` splitting for
//! `/resolve`, and even-hex lowercase normalization for `/input`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

const VALID_RELATIONS: [&str; 4] = ["about", "anchored-to-part", "derived-from", "talk-for"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn parse_line_is_total_and_non_slash_lines_are_chat(
        any_input in ".*",
        chat_body in "[^/].*",
    ) {
        let parsed = parse_line(&any_input);
        prop_assert_eq!(parsed.is_none(), any_input.is_empty());

        prop_assert_eq!(parse_line(&chat_body), Some(WorldLine::Chat(chat_body)));
    }

    #[test]
    fn bare_verbs_require_ascii_space_boundary_and_reject_tab_or_glued_suffix(
        (verb, expected) in prop_oneof![
            Just(("/help", WorldLine::Help)),
            Just(("/quit", WorldLine::Quit)),
            Just(("/stats", WorldLine::Stats)),
            Just(("/caps", WorldLine::Caps)),
            Just(("/queue", WorldLine::Queue)),
            Just(("/flush", WorldLine::Flush)),
        ],
        trailing in "[a-zA-Z0-9_-]{1,16}",
    ) {
        prop_assert_eq!(parse_line(verb), Some(expected.clone()));
        prop_assert_eq!(parse_line(&format!("{verb} {trailing}")), Some(expected));

        // Tab separator or glued suffix must fail closed as unknown command.
        prop_assert_eq!(
            parse_line(&format!("{verb}\t{trailing}")),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("{verb}{trailing}")),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
    }

    #[test]
    fn optional_prefix_verbs_trim_whitespace_and_collapse_blank_to_none(
        spaces_before in 1_usize..=5,
        spaces_after in 0_usize..=4,
        prefix in "[a-zA-Z0-9_.:/-]{1,24}",
    ) {
        let pad_l = " ".repeat(spaces_before);
        let pad_r = " ".repeat(spaces_after);

        prop_assert_eq!(parse_line("/records"), Some(WorldLine::Records { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/records{pad_l}")),
            Some(WorldLine::Records { prefix: None })
        );
        prop_assert_eq!(
            parse_line(&format!("/records{pad_l}{prefix}{pad_r}")),
            Some(WorldLine::Records { prefix: Some(prefix.clone()) })
        );

        prop_assert_eq!(parse_line("/documents"), Some(WorldLine::Documents { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/documents{pad_l}")),
            Some(WorldLine::Documents { prefix: None })
        );
        prop_assert_eq!(
            parse_line(&format!("/documents{pad_l}{prefix}{pad_r}")),
            Some(WorldLine::Documents { prefix: Some(prefix) })
        );
    }

    #[test]
    fn single_argument_verbs_preserve_interior_spaces_and_reject_blank_args(
        spaces in 1_usize..=4,
        word1 in "[a-zA-Z0-9_-]{1,12}",
        word2 in "[a-zA-Z0-9_.-]{1,12}",
    ) {
        let pad = " ".repeat(spaces);
        let name = format!("{word1} {word2}");

        prop_assert_eq!(
            parse_line("/document"),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/document{pad}")),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/document{pad}{name}  ")),
            Some(WorldLine::Document(name.clone()))
        );

        prop_assert_eq!(
            parse_line("/talk"),
            Some(WorldLine::Message("usage: /talk <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/talk{pad}")),
            Some(WorldLine::Message("usage: /talk <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/talk{pad}{name}")),
            Some(WorldLine::Talk { target: name.clone() })
        );

        prop_assert_eq!(
            parse_line("/anchors"),
            Some(WorldLine::Message("usage: /anchors <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchors{pad}")),
            Some(WorldLine::Message("usage: /anchors <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchors{pad}{name}")),
            Some(WorldLine::Anchors { target: name })
        );
    }

    #[test]
    fn logs_and_anchor_confirm_parse_full_u64_range_and_reject_non_u64(
        n in any::<u64>(),
        bad in "[a-zA-Z_-]{1,12}",
    ) {
        prop_assert_eq!(parse_line("/logs"), Some(WorldLine::Logs { seconds: None }));
        prop_assert_eq!(
            parse_line(&format!("/logs  {n}  ")),
            Some(WorldLine::Logs { seconds: Some(n) })
        );
        prop_assert_eq!(
            parse_line(&format!("/logs {bad}")),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );
        prop_assert_eq!(
            parse_line("/logs 18446744073709551616"),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );

        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm   {n} ")),
            Some(WorldLine::AnchorConfirm { proposal: n })
        );
        prop_assert_eq!(
            parse_line("/anchor confirm"),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {bad}")),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );
    }

    #[test]
    fn anchor_splits_known_relations_and_preserves_unknown_trailing_words(
        target in "[a-zA-Z0-9_:/-]{2,20}",
        rel_idx in 0_usize..4_usize,
        non_rel in "other-[a-z]{2,8}",
    ) {
        prop_assume!(target != "list" && target != "confirm");
        let relation = VALID_RELATIONS[rel_idx];
        prop_assert_eq!(
            parse_line(&format!("/anchor {target} {relation}")),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(relation.to_owned()),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor {target} {non_rel}")),
            Some(WorldLine::Anchor {
                target: format!("{target} {non_rel}"),
                relation: None,
            })
        );
    }

    #[test]
    fn resolve_splits_into_clause_and_rejects_missing_sides(
        thread in "[a-zA-Z0-9_-]{1,16}",
        target in "[a-zA-Z0-9_:/-]{1,16}",
    ) {
        prop_assert_eq!(
            parse_line("/resolve"),
            Some(WorldLine::Message(
                "usage: /resolve <thread> [into <target>]".to_owned()
            ))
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
                thread: thread.clone(),
                into: Some(target),
            })
        );
        // Production trims the argument before splitting on " into ", so a
        // trailing bare `into` has no target side to split on and stays
        // part of the (space-bearing) thread name; only a wholly blank
        // argument is the usage error.
        prop_assert_eq!(
            parse_line(&format!("/resolve {thread} into   ")),
            Some(WorldLine::Resolve {
                thread: format!("{thread} into"),
                into: None,
            })
        );
        prop_assert_eq!(
            parse_line("/resolve   "),
            Some(WorldLine::Message(
                "usage: /resolve <thread> [into <target>]".to_owned()
            ))
        );
    }

    #[test]
    fn input_normalizes_even_hex_and_rejects_odd_or_non_hex(
        pairs in prop::collection::vec("[0-9a-fA-F]{2}", 1..=24),
        odd_nib in "[0-9a-fA-F]",
        bad_char in "[g-zG-Z]",
    ) {
        let even_hex: String = pairs.concat();
        prop_assert_eq!(
            parse_line(&format!("/input  {even_hex}  ")),
            Some(WorldLine::Input(even_hex.to_ascii_lowercase()))
        );
        prop_assert_eq!(
            parse_line(&format!("/input {even_hex}{odd_nib}")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/input {even_hex}{bad_char}0")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
        prop_assert_eq!(
            parse_line("/input"),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }
}
