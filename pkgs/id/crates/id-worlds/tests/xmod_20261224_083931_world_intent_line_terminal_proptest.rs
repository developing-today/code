//! Cross-module property-based integration tests for `world_intent`,
//! `world_line`, and `world_terminal` (Refs #20785).

use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentSource, OnMissing, Superseded,
};
use id_worlds::world_line::{WorldLine, parse_line};
use id_worlds::world_terminal::{DisplayMode, PresentationTier, TerminalProfile};
use proptest::prelude::*;
use serde_json::json;

fn arb_display_mode() -> impl Strategy<Value = DisplayMode> {
    prop_oneof![
        Just(DisplayMode::Auto),
        Just(DisplayMode::Alternate),
        Just(DisplayMode::Primary),
        Just(DisplayMode::Text),
    ]
}

proptest! {
    #[test]
    fn intent_resolver_rejects_late_future_wrong_version_and_foreign_owner(
        open_tick in 1_u64..10_000,
        bad_version in 2_u32..100,
        delta in 1_u64..50,
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            "hero",
            EntityConfig {
                owner: "alice".to_owned(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Hold,
            },
        );

        let late_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick - 1,
            entity: "hero".to_owned(),
            action: json!({"move": "north"}),
            expires_tick: open_tick - 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", late_doc),
            Err(IntentRefusal::Late)
        );

        let future_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick + delta,
            entity: "hero".to_owned(),
            action: json!({"move": "south"}),
            expires_tick: open_tick + delta,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", future_doc),
            Err(IntentRefusal::Malformed)
        );

        let wrong_ver = IntentDoc {
            intent_version: bad_version,
            tick: open_tick,
            entity: "hero".to_owned(),
            action: json!({"move": "east"}),
            expires_tick: open_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", wrong_ver),
            Err(IntentRefusal::Malformed)
        );

        let bad_exp = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: "hero".to_owned(),
            action: json!({"move": "west"}),
            expires_tick: open_tick + 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", bad_exp),
            Err(IntentRefusal::Malformed)
        );

        let foreign = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: "hero".to_owned(),
            action: json!({"move": "up"}),
            expires_tick: open_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "mallory", foreign),
            Err(IntentRefusal::EntityNotOwned)
        );
    }

    #[test]
    fn intent_resolver_blending_fallback_and_checkpoint_round_trip(
        open_tick in 1_u64..5_000,
        delegate_wins in any::<bool>(),
        hold_on_missing in any::<bool>(),
        human_val in -100_i64..100,
        fn_val in -100_i64..100,
    ) {
        let blending = if delegate_wins {
            Blending::DelegateWins
        } else {
            Blending::HumanWins
        };
        let on_missing = if hold_on_missing {
            OnMissing::Hold
        } else {
            OnMissing::Repeat
        };

        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            "unit-1",
            EntityConfig {
                owner: "alice".to_owned(),
                blending,
                on_missing,
            },
        );

        let h_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: "unit-1".to_owned(),
            action: json!({"h": human_val}),
            expires_tick: open_tick,
        };
        let f_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: "unit-1".to_owned(),
            action: json!({"f": fn_val}),
            expires_tick: open_tick,
        };
        prop_assert!(resolver.submit_doc(Channel::Human, "alice", h_doc).is_ok());
        prop_assert!(resolver.submit_doc(Channel::Function, "alice", f_doc).is_ok());

        let cp = resolver.checkpoint();
        let mut restored = match IntentResolver::from_checkpoint(cp) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("checkpoint restore failed: {err}"))),
        };

        let tick1 = restored.close();
        prop_assert_eq!(tick1.tick_id, open_tick);
        prop_assert_eq!(tick1.effective.len(), 1);
        let eff = &tick1.effective[0];
        if delegate_wins {
            prop_assert_eq!(eff.source, IntentSource::Function);
            prop_assert_eq!(eff.action.as_ref(), Some(&json!({"f": fn_val})));
            prop_assert_eq!(
                eff.superseded.as_ref().map(|s| s.source),
                Some(Superseded::SupersededByDelegate)
            );
        } else {
            prop_assert_eq!(eff.source, IntentSource::Human);
            prop_assert_eq!(eff.action.as_ref(), Some(&json!({"h": human_val})));
            prop_assert_eq!(
                eff.superseded.as_ref().map(|s| s.source),
                Some(Superseded::SupersededByHuman)
            );
        }

        let tick2 = restored.close();
        prop_assert_eq!(tick2.tick_id, open_tick + 1);
        let eff2 = &tick2.effective[0];
        if hold_on_missing {
            prop_assert_eq!(&eff2.action, &None);
        } else {
            prop_assert_eq!(&eff2.action, &eff.action);
        }
    }

    #[test]
    fn world_line_parse_line_handles_empty_plain_chat_and_tab_boundaries(
        chat_text in "[a-zA-Z0-9][a-zA-Z0-9 ]{0,32}",
        seconds in 1_u64..3600,
    ) {
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&chat_text), Some(WorldLine::Chat(chat_text)));

        prop_assert_eq!(parse_line("/stats"), Some(WorldLine::Stats));
        prop_assert_eq!(parse_line("/caps"), Some(WorldLine::Caps));
        prop_assert_eq!(parse_line("/queue"), Some(WorldLine::Queue));
        prop_assert_eq!(parse_line("/flush"), Some(WorldLine::Flush));
        prop_assert_eq!(parse_line("/help"), Some(WorldLine::Help));
        prop_assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
        prop_assert_eq!(
            parse_line(&format!("/logs {seconds}")),
            Some(WorldLine::Logs {
                seconds: Some(seconds),
            })
        );

        prop_assert!(matches!(parse_line("/help\tme"), Some(WorldLine::Message(_))));
        prop_assert!(matches!(
            parse_line(&format!("/logs\t{seconds}")),
            Some(WorldLine::Message(_))
        ), "expected Some");
    }

    #[test]
    fn terminal_profile_tier_hierarchy_and_keyboard_orthogonality(
        cpr in any::<bool>(),
        indexed in any::<bool>(),
        kitty_gfx in any::<bool>(),
        sixel_gfx in any::<bool>(),
        sync_out in any::<bool>(),
        kitty_kbd in any::<bool>(),
    ) {
        let p_a = TerminalProfile {
            cursor_position_report: cpr,
            indexed_color: indexed,
            kitty_graphics: kitty_gfx,
            sixel_graphics: sixel_gfx,
            synchronized_output: sync_out,
            kitty_keyboard: kitty_kbd,
            ..TerminalProfile::default()
        };
        let p_b = TerminalProfile {
            kitty_keyboard: !kitty_kbd,
            ..p_a
        };

        let expected = if (kitty_gfx || sixel_gfx) && sync_out {
            PresentationTier::Tier1
        } else if cpr && indexed {
            PresentationTier::Tier2
        } else {
            PresentationTier::Tier3
        };
        prop_assert_eq!(p_a.tier(), expected);
        prop_assert_eq!(p_b.tier(), expected);
    }

    #[test]
    fn display_mode_parse_round_trip_and_alt_screen_invariants(
        mode in arb_display_mode(),
        bad in "xmode_[a-z0-9]{1,10}",
    ) {
        prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        prop_assert_eq!(DisplayMode::parse(&bad), None);
        let expected_alt = matches!(mode, DisplayMode::Auto | DisplayMode::Alternate);
        prop_assert_eq!(mode.uses_alt_screen(), expected_alt);
    }
}
