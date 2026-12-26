//! Property-based tests for `world_hub`, `world_intent`, and `world_line`
//! (`Refs #20785`).

use id_worlds::world_hub::{
    DEFAULT_WORLD_NAME, HubLimits, MAX_WORLD_NAME_BYTES, ResolveError, WorldInfo, directory_json,
    validate_world_name,
};
use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentResolver, IntentSource,
    OnMissing, Superseded,
};
use id_worlds::world_line::{WorldLine, parse_line};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn world_hub_validate_world_name_accepts_valid_and_rejects_invalid(
        valid in "[a-z0-9_-]{1,64}",
        extra in 1_usize..32_usize,
        upper in "[A-Z][a-z0-9_-]{0,12}",
    ) {
        prop_assert_eq!(DEFAULT_WORLD_NAME, "lobby");
        prop_assert_eq!(MAX_WORLD_NAME_BYTES, 64);
        prop_assert!(validate_world_name(&valid).is_ok());
        prop_assert!(validate_world_name("").is_err());
        prop_assert!(validate_world_name(&"a".repeat(MAX_WORLD_NAME_BYTES + extra)).is_err());
        prop_assert!(validate_world_name(&upper).is_err());
        prop_assert!(validate_world_name("../escape").is_err());
    }

    #[test]
    fn world_hub_directory_json_and_resolve_error_messages_are_well_formed(
        name in "[a-z][a-z0-9_-]{0,20}",
        open in any::<bool>(),
        presence in 0_usize..10_000_usize,
    ) {
        let limits = HubLimits::default();
        prop_assert!(limits.max_open_worlds > 0);
        prop_assert!(limits.max_sessions > 0);

        for err in [
            ResolveError::UnknownWorld,
            ResolveError::InvalidName,
            ResolveError::Busy,
            ResolveError::TooManyWorlds,
            ResolveError::StorageQuota,
            ResolveError::Unavailable,
        ] {
            prop_assert!(!err.message().is_empty());
        }

        let json = directory_json(
            &[WorldInfo {
                name: name.clone(),
                open,
                presence,
            }],
            &name,
        );
        prop_assert_eq!(json["default"].as_str(), Some(name.as_str()));
        prop_assert_eq!(json["worlds"][0]["name"].as_str(), Some(name.as_str()));
        prop_assert_eq!(json["worlds"][0]["loaded"].as_bool(), Some(open));
        prop_assert_eq!(json["worlds"][0]["presence"].as_u64(), Some(presence as u64));
    }

    #[test]
    fn world_intent_human_wins_and_checkpoint_roundtrip_repeats_action(
        entity in "[a-z][a-z0-9_-]{1,16}",
        owner in "[a-z][a-z0-9_-]{1,12}",
        start_tick in 1_u64..10_000_u64,
        fn_dir in "[a-z]{2,8}",
        human_dir in "[a-z]{2,8}",
    ) {
        let mut resolver = IntentResolver::new(start_tick);
        resolver.configure(
            &entity,
            EntityConfig {
                owner: owner.clone(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Repeat,
            },
        );

        resolver
            .submit_doc(
                Channel::Function,
                &owner,
                IntentDoc {
                    intent_version: INTENT_VERSION,
                    tick: start_tick,
                    entity: entity.clone(),
                    action: json!({ "move": fn_dir }),
                    expires_tick: start_tick,
                },
            )
            .map_err(|e| TestCaseError::fail(format!("submit function doc failed: {e:?}")))?;

        resolver
            .submit_doc(
                Channel::Human,
                &owner,
                IntentDoc {
                    intent_version: INTENT_VERSION,
                    tick: start_tick,
                    entity: entity.clone(),
                    action: json!({ "move": human_dir.clone() }),
                    expires_tick: start_tick,
                },
            )
            .map_err(|e| TestCaseError::fail(format!("submit human doc failed: {e:?}")))?;

        let closed = resolver.close();
        prop_assert_eq!(closed.tick_id, start_tick);
        prop_assert_eq!(closed.effective.len(), 1);
        prop_assert_eq!(closed.effective[0].source, IntentSource::Human);
        let sup = closed.effective[0]
            .superseded
            .as_ref()
            .ok_or_else(|| TestCaseError::fail("expected superseded function intent"))?;
        prop_assert_eq!(sup.source, Superseded::SupersededByHuman);

        let cp = resolver.checkpoint();
        let mut restored = IntentResolver::from_checkpoint(cp)
            .map_err(|e| TestCaseError::fail(format!("from_checkpoint failed: {e}")))?;
        prop_assert_eq!(restored.open_tick(), start_tick.saturating_add(1));

        let next = restored.close();
        prop_assert_eq!(next.effective.len(), 1);
        prop_assert_eq!(next.effective[0].source, IntentSource::FallbackRepeat);
        prop_assert_eq!(
            next.effective[0].action.clone(),
            Some(json!({ "move": human_dir }))
        );
    }

    #[test]
    fn world_line_parse_line_handles_chat_and_bare_commands(
        chat in "[A-Za-z0-9][A-Za-z0-9 _.-]{0,40}",
        tail in "[a-z0-9]{1,12}",
    ) {
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&chat), Some(WorldLine::Chat(chat)));
        prop_assert_eq!(parse_line("/help"), Some(WorldLine::Help));
        prop_assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
        prop_assert_eq!(parse_line("/stats"), Some(WorldLine::Stats));
        prop_assert_eq!(parse_line("/caps"), Some(WorldLine::Caps));
        prop_assert_eq!(parse_line("/queue"), Some(WorldLine::Queue));
        prop_assert_eq!(parse_line("/flush"), Some(WorldLine::Flush));
        let tabbed = format!("/help\t{tail}");
        prop_assert!(matches!(parse_line(&tabbed), Some(WorldLine::Message(_))));
    }

    #[test]
    fn world_line_parse_line_extracts_records_logs_and_resolve_args(
        prefix in "[a-z][a-z0-9/_-]{1,16}",
        secs in 1_u64..3600_u64,
        thread in "[a-z][a-z0-9_-]{1,12}",
        doc in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let rec_cmd = format!("/records {prefix}");
        prop_assert_eq!(
            parse_line(&rec_cmd),
            Some(WorldLine::Records { prefix: Some(prefix) })
        );

        let logs_cmd = format!("/logs {secs}");
        prop_assert_eq!(
            parse_line(&logs_cmd),
            Some(WorldLine::Logs { seconds: Some(secs) })
        );

        let resolve_cmd = format!("/resolve {thread} into {doc}");
        prop_assert_eq!(
            parse_line(&resolve_cmd),
            Some(WorldLine::Resolve {
                thread,
                into: Some(doc),
            })
        );
    }
}
