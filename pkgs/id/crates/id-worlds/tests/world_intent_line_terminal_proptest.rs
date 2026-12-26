//! Property-based tests for `world_intent`, `world_line`, and `world_terminal`
//! (Refs #20785).
//!
//! ABI scope: host-side native Rust property test exercising `world_intent`,
//! `world_line`, and `world_terminal` in-process. Does not export or invoke
//! Wasm32 guest `plaza_*` (`../../../examples/roc-world/ABI.md`), browser
//! Wasm32 `web_*` (`../../../examples/roc-web-wasm/ABI.md`), or native
//! `x64musl` stdio (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentSource, OnMissing, Superseded,
};
use id_worlds::world_line::{WorldLine, parse_line};
use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, PresentationTier, TerminalProfile, TextDelta,
    encode_kitty_graphics, encode_sixel,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_blending() -> impl Strategy<Value = Blending> {
    prop_oneof![Just(Blending::HumanWins), Just(Blending::DelegateWins)]
}

fn arb_on_missing() -> impl Strategy<Value = OnMissing> {
    prop_oneof![Just(OnMissing::Repeat), Just(OnMissing::Hold)]
}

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
    fn intent_resolver_blending_and_fallback_invariants(
        open_tick in 1u64..10_000,
        blending in arb_blending(),
        on_missing in arb_on_missing(),
        human_val in -1000i64..1000,
        func_val in -1000i64..1000,
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            "hero",
            EntityConfig {
                owner: "alice".to_owned(),
                blending,
                on_missing,
            },
        );

        let human_action = json!({ "dx": human_val });
        let func_action = json!({ "dx": func_val });

        resolver
            .submit_doc(
                Channel::Human,
                "alice",
                IntentDoc {
                    intent_version: INTENT_VERSION,
                    tick: open_tick,
                    entity: "hero".to_owned(),
                    action: human_action.clone(),
                    expires_tick: open_tick,
                },
            )
            .unwrap();
        resolver
            .submit_doc(
                Channel::Function,
                "alice",
                IntentDoc {
                    intent_version: INTENT_VERSION,
                    tick: open_tick,
                    entity: "hero".to_owned(),
                    action: func_action.clone(),
                    expires_tick: open_tick,
                },
            )
            .unwrap();

        let tick1 = resolver.close();
        prop_assert_eq!(tick1.tick_id, open_tick);
        prop_assert_eq!(tick1.intent_version, INTENT_VERSION);
        prop_assert_eq!(resolver.open_tick(), open_tick + 1);
        prop_assert_eq!(tick1.effective.len(), 1);

        let eff = &tick1.effective[0];
        match blending {
            Blending::HumanWins => {
                prop_assert_eq!(eff.source, IntentSource::Human);
                prop_assert_eq!(eff.action.as_ref(), Some(&human_action));
                let sup = eff.superseded.as_ref().unwrap();
                prop_assert_eq!(sup.source, Superseded::SupersededByHuman);
                prop_assert_eq!(&sup.action, &func_action);
                prop_assert_eq!(resolver.last_action("hero"), Some(&human_action));
            }
            Blending::DelegateWins => {
                prop_assert_eq!(eff.source, IntentSource::Function);
                prop_assert_eq!(eff.action.as_ref(), Some(&func_action));
                let sup = eff.superseded.as_ref().unwrap();
                prop_assert_eq!(sup.source, Superseded::SupersededByDelegate);
                prop_assert_eq!(&sup.action, &human_action);
                prop_assert_eq!(resolver.last_action("hero"), Some(&func_action));
            }
        }

        // Next tick with no submissions exercises the configured fallback.
        let tick2 = resolver.close();
        prop_assert_eq!(tick2.tick_id, open_tick + 1);
        let eff2 = &tick2.effective[0];
        prop_assert!(eff2.superseded.is_none());
        match on_missing {
            OnMissing::Repeat => {
                prop_assert_eq!(eff2.source, IntentSource::FallbackRepeat);
                prop_assert_eq!(&eff2.action, &eff.action);
            }
            OnMissing::Hold => {
                prop_assert_eq!(eff2.source, IntentSource::FallbackHold);
                prop_assert_eq!(&eff2.action, &None);
            }
        }
    }

    #[test]
    fn intent_resolver_refusal_paths(
        open_tick in 2u64..10_000,
        bad_version in (INTENT_VERSION + 1)..(INTENT_VERSION + 100),
        delta in 1u64..50,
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

        let wrong_version = IntentDoc {
            intent_version: bad_version,
            tick: open_tick,
            entity: "hero".to_owned(),
            action: json!(1),
            expires_tick: open_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", wrong_version),
            Err(IntentRefusal::Malformed)
        );

        let wrong_expiry = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: "hero".to_owned(),
            action: json!(1),
            expires_tick: open_tick + delta,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", wrong_expiry),
            Err(IntentRefusal::Malformed)
        );

        let late_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick - 1,
            entity: "hero".to_owned(),
            action: json!(1),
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
            action: json!(1),
            expires_tick: open_tick + delta,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", future_doc),
            Err(IntentRefusal::Malformed)
        );

        let wrong_owner = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: "hero".to_owned(),
            action: json!(1),
            expires_tick: open_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "mallory", wrong_owner),
            Err(IntentRefusal::EntityNotOwned)
        );
    }

    #[test]
    fn intent_resolver_checkpoint_json_roundtrip(
        open_tick in 1u64..5_000,
        blending in arb_blending(),
        on_missing in arb_on_missing(),
        payload in -500i64..500,
    ) {
        let mut live = IntentResolver::new(open_tick);
        live.configure(
            "unit",
            EntityConfig {
                owner: "bob".to_owned(),
                blending,
                on_missing,
            },
        );
        live.submit_doc(
            Channel::Human,
            "bob",
            IntentDoc {
                intent_version: INTENT_VERSION,
                tick: open_tick,
                entity: "unit".to_owned(),
                action: json!({ "v": payload }),
                expires_tick: open_tick,
            },
        )
        .unwrap();

        let cp = live.checkpoint();
        let encoded = serde_json::to_string(&cp).unwrap();
        let decoded = serde_json::from_str(&encoded).unwrap();
        let mut restored = IntentResolver::from_checkpoint(decoded).unwrap();

        prop_assert_eq!(restored.open_tick(), live.open_tick());
        prop_assert_eq!(restored.close(), live.close());
    }

    #[test]
    fn world_line_chat_and_numeric_commands_roundtrip(
        chat in "[^/][a-zA-Z0-9 _.-]{0,40}",
        seconds in 0u64..100_000,
        proposal in 1u64..10_000,
        tab_suffix in "[a-zA-Z0-9]{1,12}",
    ) {
        prop_assert_eq!(parse_line(&chat), Some(WorldLine::Chat(chat.clone())));
        prop_assert_eq!(
            parse_line(&format!("/logs {seconds}")),
            Some(WorldLine::Logs { seconds: Some(seconds) })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
        let help_line = format!("/help\t{}", tab_suffix);
        prop_assert!(matches!(
            parse_line(&help_line),
            Some(WorldLine::Message(_))
        ));
    }

    #[test]
    fn world_terminal_text_delta_oracle_and_display_mode(
        prev in prop::collection::vec("[a-zA-Z0-9 ]{0,24}", 0..16),
        next in prop::collection::vec("[a-zA-Z0-9 ]{0,24}", 0..16),
        mode in arb_display_mode(),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next);
        prop_assert_eq!(delta.full, prev.is_empty());
        prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        prop_assert_eq!(
            mode.uses_alt_screen(),
            matches!(mode, DisplayMode::Auto | DisplayMode::Alternate)
        );
    }

    #[test]
    fn world_terminal_profile_tier_and_graphics_bounds(
        cpr in any::<bool>(),
        indexed in any::<bool>(),
        kitty in any::<bool>(),
        sixel in any::<bool>(),
        sync in any::<bool>(),
        width in 1usize..=8,
        height in 1usize..=8,
        rgb_fill in any::<(u8, u8, u8)>(),
    ) {
        let profile = TerminalProfile {
            cursor_position_report: cpr,
            indexed_color: indexed,
            kitty_graphics: kitty,
            sixel_graphics: sixel,
            synchronized_output: sync,
            ..TerminalProfile::default()
        };
        let expected_tier = if (kitty || sixel) && sync {
            PresentationTier::Tier1
        } else if cpr && indexed {
            PresentationTier::Tier2
        } else {
            PresentationTier::Tier3
        };
        prop_assert_eq!(profile.tier(), expected_tier);

        let mut rgb = Vec::with_capacity(width * height * 3);
        for _ in 0..(width * height) {
            rgb.push(rgb_fill.0);
            rgb.push(rgb_fill.1);
            rgb.push(rgb_fill.2);
        }
        let kitty_out = encode_kitty_graphics(&rgb, width, height).unwrap();
        prop_assert!(kitty_out.starts_with("\x1b_Ga=T,f=24,"));
        prop_assert!(kitty_out.ends_with("\x1b\\"));

        let sixel_out = encode_sixel(&rgb, width, height).unwrap();
        prop_assert!(sixel_out.starts_with("\x1bPq"));

        // Mismatched byte lengths and zero/oversized dimensions must return None.
        prop_assert!(encode_kitty_graphics(&rgb[..rgb.len() - 1], width, height).is_none());
        prop_assert!(encode_sixel(&rgb[..rgb.len() - 1], width, height).is_none());
        prop_assert!(encode_kitty_graphics(&[], 0, height).is_none());
        prop_assert!(encode_sixel(&[], width, 0).is_none());
        prop_assert!(encode_kitty_graphics(&rgb, MAX_GRAPHICS_PIXELS + 1, 1).is_none());
    }
}
