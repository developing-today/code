//! Property-based and boundary audit tests for `id_worlds::world_line`.
//!
//! Additive audit suite verifying the unified command/chat line grammar across
//! bare verbs, `#4492` ASCII-space verb boundaries (rejecting tab separators),
//! `/input <hex>` case normalization, `#5873` object-discussion verbs
//! (`/anchor`, `/anchors`, `/talk`, `/resolve`), and `u64` numeric boundaries.

use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_plain_chat_and_unknown_slash_totality(
        first in "[a-zA-Z0-9_@#!?]",
        tail in "[a-zA-Z0-9 _.:/-]{0,40}",
        unknown_verb in "[a-z]{1,12}",
        arg in "[a-z0-9]{1,12}",
    ) {
        let chat = format!("{first}{tail}");
        prop_assert_eq!(parse_line(&chat), Some(WorldLine::Chat(chat)));

        let unknown = format!("/unknown_{unknown_verb} {arg}");
        prop_assert!(matches!(parse_line(&unknown), Some(WorldLine::Message(_))));

        // #4492: a tab is never a verb separator (world_line.rs:98-100:
        // tab-separated lines are unknown commands -> Message). The line
        // is built outside prop_assert!: a format! with a tab escape
        // inside prop_assert! fails to compile ("no argument named arg").
        for verb in ["help", "logs", "records", "anchor"] {
            let tab_line = format!("/{verb}\t{arg}");
            prop_assert!(matches!(
                parse_line(&tab_line),
                Some(WorldLine::Message(_))
            ));
        }
    }

    #[test]
    fn prop_input_hex_normalization_and_validation(
        pairs in prop::collection::vec("[0-9a-fA-F]{2}", 1..=32),
        pad in " {1,4}",
        bad_ch in "[g-zG-Z]",
    ) {
        let hex = pairs.concat();
        let line = format!("/input{pad}{hex}  ");
        prop_assert_eq!(
            parse_line(&line),
            Some(WorldLine::Input(hex.to_ascii_lowercase()))
        );

        // Odd-length hex must be rejected with usage message.
        let odd_line = format!("/input {hex}a");
        prop_assert!(matches!(parse_line(&odd_line), Some(WorldLine::Message(_))));

        // Non-hex character must be rejected even at even length.
        let bad_line = format!("/input {hex}{bad_ch}0");
        prop_assert!(matches!(parse_line(&bad_line), Some(WorldLine::Message(_))));
    }

    #[test]
    fn prop_anchor_relations_confirm_and_anchors_disambiguation(
        target in "[a-z][a-z0-9:/._-]{0,20}",
        rel in prop_oneof![
            Just("about"),
            Just("anchored-to-part"),
            Just("derived-from"),
            Just("talk-for"),
        ],
        proposal in any::<u64>(),
    ) {
        prop_assume!(target != "list" && target != "confirm");

        prop_assert_eq!(
            parse_line(&format!("/anchor {target}")),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: None,
            })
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
            Some(WorldLine::Talk { target })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
    }

    #[test]
    fn prop_records_documents_logs_and_resolve_roundtrips(
        prefix in "[a-z0-9/_-]{1,24}",
        seconds in any::<u64>(),
        thread in "[a-z0-9_-]{1,16}",
        target in "[a-z0-9_-]{1,16}",
    ) {
        prop_assert_eq!(
            parse_line(&format!("/logs  {seconds} ")),
            Some(WorldLine::Logs {
                seconds: Some(seconds),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/records  {prefix} ")),
            Some(WorldLine::Records {
                prefix: Some(prefix.clone()),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/documents  {prefix} ")),
            Some(WorldLine::Documents {
                prefix: Some(prefix.clone()),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/document  {prefix} ")),
            Some(WorldLine::Document(prefix))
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
}

#[test]
fn empty_line_bare_verbs_and_missing_arg_usage() {
    assert_eq!(parse_line(""), None);
    assert_eq!(parse_line("/help"), Some(WorldLine::Help));
    assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
    assert_eq!(parse_line("/stats"), Some(WorldLine::Stats));
    assert_eq!(parse_line("/caps"), Some(WorldLine::Caps));
    assert_eq!(parse_line("/queue"), Some(WorldLine::Queue));
    assert_eq!(parse_line("/flush"), Some(WorldLine::Flush));
    assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));

    for missing_arg in [
        "/document",
        "/document   ",
        "/anchors",
        "/anchors   ",
        "/anchor",
        "/anchor   ",
        "/anchor confirm",
        "/anchor confirm not-a-number",
        "/talk",
        "/talk   ",
        "/resolve",
        "/resolve   ",
        "/input",
        "/input   ",
    ] {
        assert!(
            matches!(parse_line(missing_arg), Some(WorldLine::Message(_))),
            "expected usage message for {missing_arg:?}"
        );
    }
}

#[test]
fn u64_max_and_overflow_numeric_boundaries() {
    assert_eq!(
        parse_line("/records"),
        Some(WorldLine::Records { prefix: None })
    );
    assert_eq!(
        parse_line("/records   "),
        Some(WorldLine::Records { prefix: None })
    );
    assert_eq!(
        parse_line("/documents"),
        Some(WorldLine::Documents { prefix: None })
    );
    assert_eq!(
        parse_line("/documents   "),
        Some(WorldLine::Documents { prefix: None })
    );
    assert_eq!(parse_line("/logs"), Some(WorldLine::Logs { seconds: None }));
    assert_eq!(
        parse_line("/logs   "),
        Some(WorldLine::Logs { seconds: None })
    );

    assert_eq!(
        parse_line("/logs 0"),
        Some(WorldLine::Logs { seconds: Some(0) })
    );
    assert_eq!(
        parse_line(&format!("/logs {}", u64::MAX)),
        Some(WorldLine::Logs {
            seconds: Some(u64::MAX),
        })
    );
    assert!(matches!(
        parse_line("/logs 18446744073709551616"),
        Some(WorldLine::Message(_))
    ));
    assert!(matches!(
        parse_line("/logs -1"),
        Some(WorldLine::Message(_))
    ));

    assert_eq!(
        parse_line("/anchor confirm 0"),
        Some(WorldLine::AnchorConfirm { proposal: 0 })
    );
    assert_eq!(
        parse_line(&format!("/anchor confirm {}", u64::MAX)),
        Some(WorldLine::AnchorConfirm { proposal: u64::MAX })
    );
    assert!(matches!(
        parse_line("/anchor confirm 18446744073709551616"),
        Some(WorldLine::Message(_))
    ));
}
