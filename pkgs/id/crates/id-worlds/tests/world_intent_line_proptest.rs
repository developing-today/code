//! Property-based invariant tests for `world_intent` and `world_line`
//! (Wave 21 audit, Refs #20785).

use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentSource, OnMissing, Superseded,
};
use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;

fn make_doc(tick: u64, entity: &str, action_val: i64) -> IntentDoc {
    IntentDoc {
        intent_version: INTENT_VERSION,
        tick,
        entity: entity.to_owned(),
        action: serde_json::json!({ "move": action_val }),
        expires_tick: tick,
    }
}

proptest! {
    #[test]
    fn intent_resolver_blending_precedence_human_vs_delegate(
        open_tick in 1u64..1000,
        human_val in any::<i64>(),
        fn_val in any::<i64>(),
        delegate_wins in any::<bool>(),
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        let blending = if delegate_wins {
            Blending::DelegateWins
        } else {
            Blending::HumanWins
        };
        resolver.configure(
            "hero",
            EntityConfig {
                owner: "alice".to_owned(),
                blending,
                on_missing: OnMissing::Hold,
            },
        );

        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", make_doc(open_tick, "hero", human_val)),
            Ok(())
        );
        prop_assert_eq!(
            resolver.submit_doc(Channel::Function, "alice", make_doc(open_tick, "hero", fn_val)),
            Ok(())
        );

        let closed = resolver.close();
        prop_assert_eq!(resolver.open_tick(), open_tick.saturating_add(1));
        prop_assert_eq!(closed.effective.len(), 1);
        let eff = &closed.effective[0];
        if delegate_wins {
            prop_assert_eq!(eff.source, IntentSource::Function);
            prop_assert_eq!(eff.action.clone(), Some(serde_json::json!({ "move": fn_val })));
            let Some(sup) = &eff.superseded else {
                return Err(TestCaseError::fail("expected superseded human intent"));
            };
            prop_assert_eq!(sup.source, Superseded::SupersededByDelegate);
            prop_assert_eq!(sup.action.clone(), serde_json::json!({ "move": human_val }));
        } else {
            prop_assert_eq!(eff.source, IntentSource::Human);
            prop_assert_eq!(eff.action.clone(), Some(serde_json::json!({ "move": human_val })));
            let Some(sup) = &eff.superseded else {
                return Err(TestCaseError::fail("expected superseded function intent"));
            };
            prop_assert_eq!(sup.source, Superseded::SupersededByHuman);
            prop_assert_eq!(sup.action.clone(), serde_json::json!({ "move": fn_val }));
        }
    }

    #[test]
    fn intent_resolver_on_missing_repeat_vs_hold_behavior(
        open_tick in 1u64..1000,
        act_val in any::<i64>(),
        use_repeat in any::<bool>(),
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            "ship",
            EntityConfig {
                owner: "bob".to_owned(),
                blending: Blending::HumanWins,
                on_missing: if use_repeat {
                    OnMissing::Repeat
                } else {
                    OnMissing::Hold
                },
            },
        );

        // First empty tick before any action.
        let t0 = resolver.close();
        let eff0 = &t0.effective[0];
        if use_repeat {
            prop_assert_eq!(eff0.source, IntentSource::FallbackNone);
        } else {
            prop_assert_eq!(eff0.source, IntentSource::FallbackHold);
        }
        prop_assert_eq!(eff0.action.clone(), None);

        // Submit an action on tick open_tick + 1.
        let t1_num = resolver.open_tick();
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "bob", make_doc(t1_num, "ship", act_val)),
            Ok(())
        );
        let _ = resolver.close();

        // Next empty tick should repeat if Repeat, or hold with None if Hold.
        let t2 = resolver.close();
        let eff2 = &t2.effective[0];
        if use_repeat {
            prop_assert_eq!(eff2.source, IntentSource::FallbackRepeat);
            prop_assert_eq!(eff2.action.clone(), Some(serde_json::json!({ "move": act_val })));
        } else {
            prop_assert_eq!(eff2.source, IntentSource::FallbackHold);
            prop_assert_eq!(eff2.action.clone(), None);
        }
    }

    #[test]
    fn intent_resolver_refuses_bad_version_expiry_late_future_and_unowned(
        open_tick in 2u64..1000,
        bad_version in 2u32..100,
        future_delta in 1u64..100,
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            "unit",
            EntityConfig {
                owner: "carol".to_owned(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Hold,
            },
        );

        // Bad schema version -> Malformed.
        let mut bad_ver = make_doc(open_tick, "unit", 1);
        bad_ver.intent_version = bad_version;
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "carol", bad_ver),
            Err(IntentRefusal::Malformed)
        );

        // Mismatched expires_tick -> Malformed.
        let mut bad_exp = make_doc(open_tick, "unit", 1);
        bad_exp.expires_tick = open_tick.saturating_add(1);
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "carol", bad_exp),
            Err(IntentRefusal::Malformed)
        );

        // Late tick -> Late.
        prop_assert_eq!(
            resolver.submit_doc(
                Channel::Human,
                "carol",
                make_doc(open_tick.saturating_sub(1), "unit", 1)
            ),
            Err(IntentRefusal::Late)
        );

        // Future tick -> Malformed.
        prop_assert_eq!(
            resolver.submit_doc(
                Channel::Human,
                "carol",
                make_doc(open_tick.saturating_add(future_delta), "unit", 1)
            ),
            Err(IntentRefusal::Malformed)
        );

        // Wrong submitter -> EntityNotOwned.
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "mallory", make_doc(open_tick, "unit", 1)),
            Err(IntentRefusal::EntityNotOwned)
        );

        // Undecodable bytes -> Malformed.
        prop_assert_eq!(
            resolver.submit(Channel::Human, "carol", b"{not-json"),
            Err(IntentRefusal::Malformed)
        );
    }

    #[test]
    fn intent_resolver_checkpoint_roundtrip_preserves_state(
        open_tick in 1u64..1000,
        val in any::<i64>(),
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            "drone",
            EntityConfig {
                owner: "dave".to_owned(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Repeat,
            },
        );
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "dave", make_doc(open_tick, "drone", val)),
            Ok(())
        );
        let _ = resolver.close();

        let cp = resolver.checkpoint();
        let restored = match IntentResolver::from_checkpoint(cp) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("from_checkpoint failed: {err}"))),
        };
        prop_assert_eq!(restored.open_tick(), resolver.open_tick());
        prop_assert_eq!(restored.last_action("drone"), resolver.last_action("drone"));
    }

    #[test]
    fn world_line_parse_plain_chat_and_empty_line_invariants(
        first_char in "[a-zA-Z0-9]",
        rest in "[a-zA-Z0-9 _.-]{0,32}",
    ) {
        prop_assert_eq!(parse_line(""), None);
        let chat = format!("{first_char}{rest}");
        prop_assert_eq!(parse_line(&chat), Some(WorldLine::Chat(chat)));
    }

    #[test]
    fn world_line_parse_verbs_and_reject_tab_boundaries(
        prefix in "[a-z0-9_]{1,12}",
        seconds in 1u64..3600,
        // `/input` accepts only even-length hex (whole bytes).
        hex_payload in prop::collection::vec("[0-9a-f]{2}", 1..=8).prop_map(|parts| parts.concat()),
        target in "[a-z0-9-]{2,12}",
    ) {
        prop_assert_eq!(parse_line("/stats"), Some(WorldLine::Stats));
        prop_assert_eq!(parse_line("/caps"), Some(WorldLine::Caps));
        prop_assert_eq!(parse_line("/help"), Some(WorldLine::Help));
        prop_assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
        prop_assert_eq!(parse_line("/queue"), Some(WorldLine::Queue));
        prop_assert_eq!(parse_line("/flush"), Some(WorldLine::Flush));
        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/records {prefix}")),
            Some(WorldLine::Records {
                prefix: Some(prefix),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/logs {seconds}")),
            Some(WorldLine::Logs {
                seconds: Some(seconds),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/input {hex_payload}")),
            Some(WorldLine::Input(hex_payload))
        );
        prop_assert_eq!(
            parse_line(&format!("/talk {target}")),
            Some(WorldLine::Talk { target })
        );

        // Tabs are not verb separators (#4492): must return Message, never Help or Logs.
        prop_assert!(matches!(parse_line("/help\tme"), Some(WorldLine::Message(_))));
        prop_assert!(matches!(parse_line(&format!("/logs\t{}", seconds)), Some(WorldLine::Message(_))), "assertion failed");
    }
}
