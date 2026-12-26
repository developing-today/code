//! Property-based tests for `id_worlds::world_line::parse_line`.
//!
//! Covers empty-line handling, plain chat passthrough, ASCII-space vs. tab
//! verb boundaries, `/logs`, `/input`, `/records`, `/documents`, `/document`,
//! `/anchor`, `/anchors`, `/talk`, `/resolve`, and unknown-command rejection.

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

proptest! {
    #[test]
    fn non_slash_non_empty_lines_always_parse_as_chat(
        first in "[^/]",
        rest in "[^\r\n]{0,64}",
    ) {
        let line = format!("{first}{rest}");
        prop_assert_eq!(parse_line(&line), Some(WorldLine::Chat(line)));
    }

    #[test]
    fn tab_after_known_verb_is_never_a_separator(
        verb in prop::sample::select(vec![
            "/help", "/quit", "/stats", "/caps", "/queue", "/flush",
            "/records", "/documents", "/document", "/logs",
            "/anchor", "/anchors", "/talk", "/resolve", "/input",
        ]),
        arg in "[a-z0-9]{1,12}",
    ) {
        let line = format!("{verb}\t{arg}");
        prop_assert_eq!(
            parse_line(&line),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
    }

    #[test]
    fn logs_parses_valid_u64_with_arbitrary_spaces_and_rejects_non_numeric(
        spaces in " {1,6}",
        secs in any::<u64>(),
        bad in "[a-z]{1,8}",
    ) {
        let ok_line = format!("/logs{spaces}{secs}");
        prop_assert_eq!(
            parse_line(&ok_line),
            Some(WorldLine::Logs { seconds: Some(secs) })
        );
        let bare = format!("/logs{spaces}");
        prop_assert_eq!(parse_line(&bare), Some(WorldLine::Logs { seconds: None }));
        let bad_line = format!("/logs {bad}");
        prop_assert_eq!(
            parse_line(&bad_line),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );
    }

    #[test]
    fn input_normalizes_even_hex_to_lowercase_and_rejects_odd_or_non_hex(
        bytes in prop::collection::vec(any::<u8>(), 1..32),
        uppercase in any::<bool>(),
        spaces in " {1,4}",
    ) {
        let hex: String = bytes
            .iter()
            .map(|b| if uppercase { format!("{b:02X}") } else { format!("{b:02x}") })
            .collect();
        let expected = hex.to_ascii_lowercase();
        let line = format!("/input{spaces}{hex}");
        prop_assert_eq!(parse_line(&line), Some(WorldLine::Input(expected)));

        // Odd-length hex is rejected
        let odd_line = format!("/input {hex}a");
        prop_assert_eq!(
            parse_line(&odd_line),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );

        // Non-hex character is rejected
        let bad_line = format!("/input {hex}zz");
        prop_assert_eq!(
            parse_line(&bad_line),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }

    #[test]
    fn anchor_relations_and_confirm_roundtrip(
        target in "[a-z][a-z0-9:-]{1,20}",
        rel in prop::sample::select(vec![
            "about", "anchored-to-part", "derived-from", "talk-for",
        ]),
        proposal in any::<u64>(),
    ) {
        prop_assume!(target != "list" && target != "confirm");

        let with_rel = format!("/anchor {target} {rel}");
        prop_assert_eq!(
            parse_line(&with_rel),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(rel.to_owned()),
            })
        );

        let without_rel = format!("/anchor {target}");
        prop_assert_eq!(
            parse_line(&without_rel),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: None,
            })
        );

        let confirm = format!("/anchor confirm {proposal}");
        prop_assert_eq!(parse_line(&confirm), Some(WorldLine::AnchorConfirm { proposal }));
        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
    }

    #[test]
    fn resolve_with_and_without_into_target(
        thread in "[a-z0-9_-]{1,16}",
        target in "[a-z0-9_/:.-]{1,20}",
    ) {
        prop_assume!(!thread.contains(" into ") && !target.contains(" into "));

        let bare = format!("/resolve {thread}");
        prop_assert_eq!(
            parse_line(&bare),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: None,
            })
        );

        let with_into = format!("/resolve {thread} into {target}");
        prop_assert_eq!(
            parse_line(&with_into),
            Some(WorldLine::Resolve {
                thread,
                into: Some(target),
            })
        );
    }

    #[test]
    fn parser_never_panics_on_arbitrary_utf8(line in ".*") {
        let out = parse_line(&line);
        if line.is_empty() {
            prop_assert_eq!(out, None);
        } else {
            prop_assert!(out.is_some());
        }
    }
}
