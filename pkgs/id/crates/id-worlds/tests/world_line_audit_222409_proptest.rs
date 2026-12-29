//! Property-based integration tests for [`id_worlds::world_line::parse_line`].
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/world_line.rs`
//! (run `20261228-222409`, `Refs #20785`).
//!
//! Exercises the unified line grammar shared across SSH command mode,
//! `id world join` stdin pump, and CLI one-offs:
//! - Empty and plain chat lines (verbatim preservation without trimming);
//! - Uniform ASCII-space verb boundary vs tab rejection (`#4492`);
//! - Nullary verbs (`/help`, `/quit`, `/stats`, `/caps`, `/queue`, `/flush`);
//! - Optional-prefix (`/records`, `/documents`) and required-argument
//!   (`/document`, `/anchors`, `/talk`) trimming and interior-space preservation;
//! - Numeric parsing and `u64` overflow refusal (`/logs`, `/anchor confirm`);
//! - `/anchor` relation extraction (`about`, `anchored-to-part`,
//!   `derived-from`, `talk-for`) and `/anchor list` precedence;
//! - `/resolve <thread> [into <target>]` splitting and `/input <hex>` validation.

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

fn ascii_spaces(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(Just(' '), min..=max)
        .prop_map(|chars| chars.into_iter().collect())
}

fn non_empty_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:-]{1,24}"
}

fn multi_word_phrase() -> impl Strategy<Value = String> {
    proptest::collection::vec("[a-zA-Z0-9._:-]{1,12}", 1..=3)
        .prop_map(|parts| parts.join(" "))
}

proptest! {
    /// Any non-empty line that does not start with `'/'` parses as
    /// `WorldLine::Chat` with the exact input string preserved verbatim.
    #[test]
    fn non_slash_non_empty_lines_are_verbatim_chat(
        first in "[^/]",
        rest in "[a-zA-Z0-9 \t._:/-]{0,48}",
    ) {
        let line = format!("{first}{rest}");
        prop_assert_eq!(parse_line(&line), Some(WorldLine::Chat(line)));
    }

    /// Bare nullary verbs match both exact form and ASCII-space-suffixed form,
    /// while a tab immediately after the verb is rejected as an unknown command
    /// (`#4492` uniform verb-boundary rule).
    #[test]
    fn nullary_verbs_honor_space_boundary_and_reject_tab(
        verb_idx in 0usize..6,
        pad in ascii_spaces(1, 4),
        tail in "[a-zA-Z0-9_-]{0,16}",
    ) {
        let verbs: [(&str, WorldLine); 6] = [
            ("/help", WorldLine::Help),
            ("/quit", WorldLine::Quit),
            ("/stats", WorldLine::Stats),
            ("/caps", WorldLine::Caps),
            ("/queue", WorldLine::Queue),
            ("/flush", WorldLine::Flush),
        ];
        if let Some((verb, expected)) = verbs.get(verb_idx) {
            prop_assert_eq!(parse_line(verb), Some(expected.clone()));
            let spaced = format!("{verb}{pad}{tail}");
            prop_assert_eq!(parse_line(&spaced), Some(expected.clone()));
            let tabbed = format!("{verb}\t{tail}");
            prop_assert_eq!(
                parse_line(&tabbed),
                Some(WorldLine::Message("unknown command; type /help".to_owned()))
            );
        }
    }

    /// `/records` and `/documents` normalize whitespace-only remainders to `None`
    /// and trim outer spaces around non-empty prefixes while preserving interior spaces.
    #[test]
    fn optional_prefix_verbs_trim_and_preserve_interior_spaces(
        lead in ascii_spaces(1, 4),
        trail in ascii_spaces(0, 4),
        phrase in multi_word_phrase(),
    ) {
        let rec_empty = format!("/records{lead}");
        prop_assert_eq!(parse_line(&rec_empty), Some(WorldLine::Records { prefix: None }));
        let rec_full = format!("/records{lead}{phrase}{trail}");
        prop_assert_eq!(
            parse_line(&rec_full),
            Some(WorldLine::Records { prefix: Some(phrase.clone()) })
        );

        let doc_empty = format!("/documents{lead}");
        prop_assert_eq!(parse_line(&doc_empty), Some(WorldLine::Documents { prefix: None }));
        let doc_full = format!("/documents{lead}{phrase}{trail}");
        prop_assert_eq!(
            parse_line(&doc_full),
            Some(WorldLine::Documents { prefix: Some(phrase) })
        );
    }

    /// `/document`, `/anchors`, and `/talk` refuse whitespace-only arguments with
    /// their usage message and preserve trimmed multi-word targets otherwise.
    #[test]
    fn required_target_verbs_enforce_non_empty_and_trim(
        lead in ascii_spaces(1, 4),
        trail in ascii_spaces(0, 4),
        phrase in multi_word_phrase(),
    ) {
        prop_assert_eq!(
            parse_line(&format!("/document{lead}")),
            Some(WorldLine::Message("usage: /document <name>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/document{lead}{phrase}{trail}")),
            Some(WorldLine::Document(phrase.clone()))
        );

        prop_assert_eq!(
            parse_line(&format!("/anchors{lead}")),
            Some(WorldLine::Message("usage: /anchors <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchors{lead}{phrase}{trail}")),
            Some(WorldLine::Anchors { target: phrase.clone() })
        );

        prop_assert_eq!(
            parse_line(&format!("/talk{lead}")),
            Some(WorldLine::Message("usage: /talk <target>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/talk{lead}{phrase}{trail}")),
            Some(WorldLine::Talk { target: phrase })
        );
    }

    /// `/logs` and `/anchor confirm` accept every valid `u64` (including `0` and
    /// `u64::MAX`) and refuse `u64` overflow or non-numeric strings with usage messages.
    #[test]
    fn numeric_verbs_roundtrip_u64_and_reject_overflow_or_alpha(
        n in any::<u64>(),
        overflow_add in 1u128..=1_000_000u128,
        lead in ascii_spaces(1, 3),
        trail in ascii_spaces(0, 3),
        bad in "[a-zA-Z]{1,10}",
    ) {
        prop_assert_eq!(
            parse_line(&format!("/logs{lead}{n}{trail}")),
            Some(WorldLine::Logs { seconds: Some(n) })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor{lead}confirm {n}{trail}")),
            Some(WorldLine::AnchorConfirm { proposal: n })
        );

        let too_big = u128::from(u64::MAX) + overflow_add;
        prop_assert_eq!(
            parse_line(&format!("/logs {too_big}")),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/logs {bad}")),
            Some(WorldLine::Message("usage: /logs [seconds]".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {too_big}")),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {bad}")),
            Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
        );
    }

    /// `/anchor <target> [relation]` extracts any of the four canonical relations
    /// when it appears as the final space-delimited word, and keeps unknown final
    /// words as part of the friendly-name target.
    #[test]
    fn anchor_extracts_canonical_relations_and_preserves_non_relations(
        target in "[a-z0-9][a-z0-9._:-]{1,16}",
        rel_idx in 0usize..4,
        other_word in "[A-Z]{2,8}",
        lead in ascii_spaces(1, 3),
    ) {
        prop_assume!(target != "list" && target != "confirm");
        let relations = ["about", "anchored-to-part", "derived-from", "talk-for"];
        if let Some(rel) = relations.get(rel_idx) {
            let with_rel = format!("/anchor{lead}{target} {rel}");
            prop_assert_eq!(
                parse_line(&with_rel),
                Some(WorldLine::Anchor {
                    target: target.clone(),
                    relation: Some((*rel).to_owned()),
                })
            );
        }

        let without_rel = format!("/anchor{lead}{target} {other_word}");
        prop_assert_eq!(
            parse_line(&without_rel),
            Some(WorldLine::Anchor {
                target: format!("{target} {other_word}"),
                relation: None,
            })
        );
    }

    /// `/resolve <thread> [into <target>]` splits on `" into "` when both sides
    /// are non-empty, and preserves single-argument threads when `" into "` is absent.
    #[test]
    fn resolve_splits_on_into_and_trims_both_sides(
        thread in non_empty_token(),
        target in non_empty_token(),
        lead in ascii_spaces(1, 3),
        mid_a in ascii_spaces(0, 2),
        mid_b in ascii_spaces(0, 2),
        trail in ascii_spaces(0, 3),
    ) {
        let single = format!("/resolve{lead}{thread}{trail}");
        prop_assert_eq!(
            parse_line(&single),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: None,
            })
        );

        let with_into = format!("/resolve{lead}{thread}{mid_a} into {mid_b}{target}{trail}");
        prop_assert_eq!(
            parse_line(&with_into),
            Some(WorldLine::Resolve {
                thread,
                into: Some(target),
            })
        );
    }

    /// `/input <hex>` accepts any non-empty even-length ASCII hex string (lowercasing
    /// uppercase digits) and rejects odd-length or non-hex payloads with usage text.
    #[test]
    fn input_lowercases_valid_even_hex_and_rejects_odd_or_invalid(
        bytes in proptest::collection::vec(any::<u8>(), 1..=32),
        uppercase in any::<bool>(),
        extra_nibble in "[0-9a-fA-F]",
        bad_char in "[g-zG-Z!@#]",
    ) {
        let mut hex = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            if uppercase {
                hex.push_str(&format!("{b:02X}"));
            } else {
                hex.push_str(&format!("{b:02x}"));
            }
        }
        let expected_lower = hex.to_ascii_lowercase();
        prop_assert_eq!(
            parse_line(&format!("/input  {hex}  ")),
            Some(WorldLine::Input(expected_lower))
        );

        let odd = format!("/input {hex}{extra_nibble}");
        prop_assert_eq!(
            parse_line(&odd),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );

        let bad = format!("/input {hex}{bad_char}0");
        prop_assert_eq!(
            parse_line(&bad),
            Some(WorldLine::Message("usage: /input <hex>".to_owned()))
        );
    }
}

#[test]
fn boundary_and_bare_command_invariants() {
    assert_eq!(parse_line(""), None);
    assert_eq!(
        parse_line("/records"),
        Some(WorldLine::Records { prefix: None })
    );
    assert_eq!(
        parse_line("/documents"),
        Some(WorldLine::Documents { prefix: None })
    );
    assert_eq!(parse_line("/logs"), Some(WorldLine::Logs { seconds: None }));
    assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
    assert_eq!(
        parse_line("/anchor"),
        Some(WorldLine::Message(
            "usage: /anchor <target> [type] | /anchor confirm <n> | /anchor list".to_owned()
        ))
    );
    assert_eq!(
        parse_line("/anchor confirm"),
        Some(WorldLine::Message("usage: /anchor confirm <n>".to_owned()))
    );
    assert_eq!(
        parse_line("/resolve"),
        Some(WorldLine::Message(
            "usage: /resolve <thread> [into <target>]".to_owned()
        ))
    );
    assert_eq!(
        parse_line("/input"),
        Some(WorldLine::Message("usage: /input <hex>".to_owned()))
    );
    assert_eq!(
        parse_line("/unknown-verb-222409"),
        Some(WorldLine::Message(
            "unknown command; type /help".to_owned()
        ))
    );
}
