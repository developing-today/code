#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `world_line`, `world_intent`, and
//! `world_terminal` (Refs #20785).
//!
//! Producer: Gemini | Timestamp: 2026-12-23T18:17:48-06:00 (2026-12-24T00:17:48Z)

use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentResolverCheckpoint, IntentSource, OnMissing, Superseded,
};
use id_worlds::world_line::{WorldLine, parse_line};
use id_worlds::world_terminal::{
    DisplayMode, PresentationTier, ProbeOutcome, TerminalProfile, TextDelta, TierPresenter,
};
use proptest::prelude::*;
use serde_json::json;

fn blending_strategy() -> impl Strategy<Value = Blending> {
    prop_oneof![Just(Blending::HumanWins), Just(Blending::DelegateWins)]
}

fn on_missing_strategy() -> impl Strategy<Value = OnMissing> {
    prop_oneof![Just(OnMissing::Repeat), Just(OnMissing::Hold)]
}

fn display_mode_strategy() -> impl Strategy<Value = DisplayMode> {
    prop_oneof![
        Just(DisplayMode::Auto),
        Just(DisplayMode::Alternate),
        Just(DisplayMode::Primary),
        Just(DisplayMode::Text),
    ]
}

fn terminal_profile_strategy() -> impl Strategy<Value = TerminalProfile> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(cpr, color, kitty, sixel, sync, kbd)| TerminalProfile {
            cursor_position_report: cpr,
            indexed_color: color,
            kitty_graphics: kitty,
            sixel_graphics: sixel,
            synchronized_output: sync,
            kitty_keyboard: kbd,
            ..TerminalProfile::default()
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_line_verb_boundary_and_hex_input_invariants(
        chat in "[a-zA-Z0-9][a-zA-Z0-9 _.-]{0,30}",
        raw_bytes in prop::collection::vec(any::<u8>(), 1..=16),
        bad_suffix in "[g-z]{1,4}",
        verb in prop_oneof![
            Just("/help"),
            Just("/quit"),
            Just("/stats"),
            Just("/caps"),
            Just("/logs"),
            Just("/records"),
        ],
    ) {
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&chat), Some(WorldLine::Chat(chat.clone())));

        // Even-length hex parses and normalizes to lowercase.
        let upper_hex: String = raw_bytes.iter().map(|b| format!("{b:02X}")).collect();
        let lower_hex = upper_hex.to_ascii_lowercase();
        prop_assert_eq!(
            parse_line(&format!("/input {upper_hex}")),
            Some(WorldLine::Input(lower_hex))
        );

        // Odd-length or non-hex input is rejected as usage message.
        let odd_hex = format!("A{upper_hex}");
        prop_assert!(matches!(
            parse_line(&format!("/input {odd_hex}")),
            Some(WorldLine::Message(_))
        ), "assertion failed");
        prop_assert!(matches!(
            parse_line(&format!("/input {bad_suffix}")),
            Some(WorldLine::Message(_))
        ), "assertion failed");

        // Tab is never a verb separator (#4492).
        prop_assert!(matches!(
            parse_line(&format!("{verb}\targ")),
            Some(WorldLine::Message(_))
        ), "assertion failed");
    }

    #[test]
    fn world_line_anchor_and_resolve_roundtrip_with_relations(
        target in "[a-z][a-z0-9-]{1,12}",
        relation in prop_oneof![
            Just("about"),
            Just("anchored-to-part"),
            Just("derived-from"),
            Just("talk-for"),
        ],
        proposal in any::<u64>(),
        thread in "[a-z][a-z0-9-]{1,12}",
        into_target in "[a-z][a-z0-9-]{1,12}",
    ) {
        prop_assert_eq!(
            parse_line(&format!("/anchor {target} {relation}")),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(relation.to_owned()),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/anchors {target}")),
            Some(WorldLine::Anchors {
                target: target.clone(),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve {thread} into {into_target}")),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: Some(into_target),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve {thread}")),
            Some(WorldLine::Resolve {
                thread,
                into: None,
            })
        );
    }

    #[test]
    fn intent_resolver_blending_fallback_and_checkpoint_roundtrip(
        open in 0_u64..=1_000,
        owner in "[a-z]{3,10}",
        entity in "[a-z]{3,10}",
        blending in blending_strategy(),
        on_missing in on_missing_strategy(),
        human_val in -100_i64..=100,
        func_val in 101_i64..=200,
    ) {
        let mut resolver = IntentResolver::new(open);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending,
                on_missing,
            },
        );

        let human_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open,
            entity: entity.clone(),
            action: json!({"dx": human_val}),
            expires_tick: open,
        };
        let func_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open,
            entity: entity.clone(),
            action: json!({"dx": func_val}),
            expires_tick: open,
        };

        resolver
            .submit_doc(Channel::Human, &owner, human_doc)
            .unwrap();
        resolver
            .submit_doc(Channel::Function, &owner, func_doc)
            .unwrap();

        // Checkpoint JSON round-trip preserves pending slots and resolution.
        let cp_json = serde_json::to_string(&resolver.checkpoint()).unwrap();
        let cp: IntentResolverCheckpoint = serde_json::from_str(&cp_json).unwrap();
        let mut restored = IntentResolver::from_checkpoint(cp).unwrap();

        let tick_orig = resolver.close();
        let tick_rest = restored.close();
        prop_assert_eq!(&tick_orig, &tick_rest);
        prop_assert_eq!(tick_orig.tick_id, open);
        prop_assert_eq!(resolver.open_tick(), open + 1);
        prop_assert_eq!(tick_orig.effective.len(), 1);

        let eff = &tick_orig.effective[0];
        match blending {
            Blending::HumanWins => {
                prop_assert_eq!(eff.source, IntentSource::Human);
                prop_assert_eq!(eff.action.as_ref(), Some(&json!({"dx": human_val})));
                let sup = eff.superseded.as_ref().unwrap();
                prop_assert_eq!(sup.source, Superseded::SupersededByHuman);
                prop_assert_eq!(&sup.action, &json!({"dx": func_val}));
            }
            Blending::DelegateWins => {
                prop_assert_eq!(eff.source, IntentSource::Function);
                prop_assert_eq!(eff.action.as_ref(), Some(&json!({"dx": func_val})));
                let sup = eff.superseded.as_ref().unwrap();
                prop_assert_eq!(sup.source, Superseded::SupersededByDelegate);
                prop_assert_eq!(&sup.action, &json!({"dx": human_val}));
            }
        }

        // Next tick with no submissions exercises the configured fallback chain.
        let fallback_tick = resolver.close();
        let fb = &fallback_tick.effective[0];
        prop_assert!(fb.superseded.is_none());
        match on_missing {
            OnMissing::Repeat => {
                prop_assert_eq!(fb.source, IntentSource::FallbackRepeat);
                prop_assert_eq!(&fb.action, &eff.action);
            }
            OnMissing::Hold => {
                prop_assert_eq!(fb.source, IntentSource::FallbackHold);
                prop_assert!(fb.action.is_none());
            }
        }
    }

    #[test]
    fn intent_resolver_refusal_codes_for_late_future_version_expiry_and_owner(
        open in 1_u64..=10_000,
        entity in "[a-z]{3,10}",
        owner in "[a-z]{3,8}",
        bad_version in 2_u32..=50,
    ) {
        let mut resolver = IntentResolver::new(open);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Repeat,
            },
        );

        let make = |version: u32, tick: u64, expires: u64| IntentDoc {
            intent_version: version,
            tick,
            entity: entity.clone(),
            action: json!(1),
            expires_tick: expires,
        };

        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, make(INTENT_VERSION, open - 1, open - 1)),
            Err(IntentRefusal::Late)
        );
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, make(INTENT_VERSION, open + 1, open + 1)),
            Err(IntentRefusal::Malformed)
        );
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, make(bad_version, open, open)),
            Err(IntentRefusal::Malformed)
        );
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, make(INTENT_VERSION, open, open + 1)),
            Err(IntentRefusal::Malformed)
        );
        let intruder = format!("{owner}-other");
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &intruder, make(INTENT_VERSION, open, open)),
            Err(IntentRefusal::EntityNotOwned)
        );

        // Valid submit followed by remove clears pending slot and remembered action.
        resolver
            .submit_doc(Channel::Human, &owner, make(INTENT_VERSION, open, open))
            .unwrap();
        let _ = resolver.close();
        prop_assert!(resolver.last_action(&entity).is_some());
        resolver.remove(&entity);
        prop_assert!(resolver.last_action(&entity).is_none());
    }

    #[test]
    fn terminal_display_mode_tier_precedence_and_text_delta_roundtrip(
        profile in terminal_profile_strategy(),
        mode in display_mode_strategy(),
        prev in prop::collection::vec("[a-zA-Z0-9 ]{0,24}", 0..=8),
        next in prop::collection::vec("[a-zA-Z0-9 ]{0,24}", 0..=8),
    ) {
        prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));

        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        let tier = mode.tier(&outcome);
        match mode {
            DisplayMode::Auto => prop_assert_eq!(tier, profile.tier()),
            DisplayMode::Text => prop_assert_eq!(tier, PresentationTier::Tier3),
            DisplayMode::Alternate | DisplayMode::Primary => {
                let expected = if (profile.kitty_graphics || profile.sixel_graphics)
                    && profile.synchronized_output
                {
                    PresentationTier::Tier1
                } else {
                    PresentationTier::Tier2
                };
                prop_assert_eq!(tier, expected);
            }
        }

        // TextDelta::between -> apply reconstructs next exactly from prev.
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next.clone());
        // TextDelta::is_empty means "no changed lines": true exactly
        // when `next` is a prefix of `prev` (world_terminal.rs between /
        // is_empty) — a pure truncation is an empty delta too.
        prop_assert_eq!(delta.is_empty(), prev.starts_with(&next));

        // TierPresenter::for_mode produces a consistent delta and updates frame counters.
        let mut presenter = TierPresenter::for_mode(profile, mode);
        prop_assert_eq!(presenter.tier(), tier);
        prop_assert_eq!(presenter.mode(), mode);
        let expected_frames = u64::from(!next.is_empty());
        let first_delta = presenter.render_text_delta(&next);
        prop_assert_eq!(first_delta.apply(&[]), next);
        // render_text_delta records a frame only for a non-empty delta
        // (world_terminal.rs); from the presenter's empty initial state
        // the delta is empty exactly when `next` is empty.
        prop_assert_eq!(presenter.counters().frames, expected_frames);
    }
}
