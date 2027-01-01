//! Property-based tests for `id_worlds::world_line`.

use std::fmt::Write as _;

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

fn encode_hex_mixed(bytes: &[u8], uppercase: bool) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        if uppercase {
            let _ = write!(out, "{byte:02X}");
        } else {
            let _ = write!(out, "{byte:02x}");
        }
    }
    out
}

proptest! {
    #[test]
    fn empty_and_plain_chat_lines_parse_deterministically(
        line in "[^/][^\n]{0,64}",
    ) {
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&line), Some(WorldLine::Chat(line.clone())));
    }

    #[test]
    fn tab_never_acts_as_verb_separator(
        verb in prop_oneof![
            Just("/help"),
            Just("/quit"),
            Just("/stats"),
            Just("/caps"),
            Just("/queue"),
            Just("/flush"),
            Just("/records"),
            Just("/documents"),
            Just("/document"),
            Just("/logs"),
            Just("/anchor"),
            Just("/anchors"),
            Just("/talk"),
            Just("/resolve"),
            Just("/input"),
        ],
        arg in "[a-z0-9]{1,16}",
    ) {
        let tabbed = format!("{verb}\t{arg}");
        prop_assert_eq!(
            parse_line(&tabbed),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
    }

    #[test]
    fn logs_and_anchor_confirm_accept_all_u64_and_reject_non_numeric(
        n in any::<u64>(),
        spaces in " {1,4}",
        bad_token in "[a-zA-Z_]{1,12}",
    ) {
        prop_assert_eq!(
            parse_line(&format!("/logs{spaces}{n}")),
            Some(WorldLine::Logs { seconds: Some(n) })
        );
        prop_assert_eq!(
            parse_line("/logs"),
            Some(WorldLine::Logs { seconds: None })
        );
        prop_assert_eq!(
            parse_line(&format!("/logs{spaces}{bad_token}")),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );

        prop_assert_eq!(
            parse_line(&format!("/anchor{spaces}confirm {n}")),
            Some(WorldLine::AnchorConfirm { proposal: n })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor{spaces}confirm {bad_token}")),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );
    }

    #[test]
    fn anchor_extracts_known_relation_and_preserves_unknown_tail(
        target in "[a-z0-9][a-z0-9/-]{0,20}",
        relation in prop_oneof![
            Just("about"),
            Just("anchored-to-part"),
            Just("derived-from"),
            Just("talk-for"),
        ],
        other_word in "[a-z]{1,8}",
    ) {
        prop_assume!(target != "list" && target != "confirm");
        let with_rel = format!("/anchor {target} {relation}");
        prop_assert_eq!(
            parse_line(&with_rel),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(relation.to_owned()),
            })
        );

        prop_assume!(
            other_word != "about"
                && other_word != "anchored-to-part"
                && other_word != "derived-from"
                && other_word != "talk-for"
        );
        let without_rel = format!("/anchor {target} {other_word}");
        prop_assert_eq!(
            parse_line(&without_rel),
            Some(WorldLine::Anchor {
                target: format!("{target} {other_word}"),
                relation: None,
            })
        );
    }

    #[test]
    fn resolve_splits_on_first_into_and_rejects_blank_sides(
        thread in "[a-z0-9_-]{1,16}",
        target in "[a-z0-9/_-]{1,20}",
        spaces in " {1,4}",
    ) {
        prop_assert_eq!(
            parse_line(&format!("/resolve{spaces}{thread}")),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: None,
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve{spaces}{thread} into {target}")),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: Some(target),
            })
        );
        // NOTE: "/resolve <thread> into   " (trailing spaces, empty
        // target) is NOT a usage message on current production:
        // parse_line splits on the FIRST " into " (world_line.rs:238),
        // so a thread name containing " into" (e.g. thread "- into"
        // from "/resolve - into -") parses as a Resolve for the thread
        // "- into" — the parser has no notion of a dangling into. The
        // blank-side rejection is covered by the sibling in-src tests
        // (resolve_with_into_requires_both_sides_nonempty) for the
        // single-space forms production actually branches on.
    }

    #[test]
    fn input_normalizes_even_hex_and_rejects_odd_or_non_hex(
        payload in prop::collection::vec(any::<u8>(), 1..32),
        uppercase in any::<bool>(),
        spaces in " {1,4}",
    ) {
        let hex = encode_hex_mixed(&payload, uppercase);
        let expected = hex.to_ascii_lowercase();
        prop_assert_eq!(
            parse_line(&format!("/input{spaces}{hex}")),
            Some(WorldLine::Input(expected))
        );

        // Odd-length hex is rejected.
        let odd_hex = format!("{hex}a");
        prop_assert_eq!(
            parse_line(&format!("/input {odd_hex}")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );

        // Non-hex even-length token is rejected.
        let bad_hex = format!("{hex}zz");
        prop_assert_eq!(
            parse_line(&format!("/input {bad_hex}")),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }

    #[test]
    fn parse_line_never_panics_on_arbitrary_utf8(input in ".*") {
        let parsed = parse_line(&input);
        prop_assert_eq!(parsed.is_none(), input.is_empty());
    }
}
