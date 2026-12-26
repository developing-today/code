//! Additive property-based tests for `id_worlds::host` (and static audit of
//! `id_worlds::world_ssh`) (Run `20261224-212716`).

use std::path::PathBuf;
use std::str::FromStr as _;

use id_worlds::host::{
    ADMIN_CREATE, AUTOMATED_TRANSITIONS, HOST_FILE_NAME, HOST_FILE_VERSION, HostFile, IDLE_CLOSE,
    LifecycleAct, LifecycleState, StateChange, WAKE_ON_CONNECT, WakeMode, census_of,
    check_operator_actor, is_automated_actor,
};
use proptest::prelude::*;

fn arb_lifecycle_state() -> impl Strategy<Value = LifecycleState> {
    prop_oneof![
        Just(LifecycleState::Live),
        Just(LifecycleState::Asleep),
        Just(LifecycleState::Archived),
    ]
}

fn arb_wake_mode() -> impl Strategy<Value = WakeMode> {
    prop_oneof![Just(WakeMode::Connect), Just(WakeMode::Operator)]
}

proptest! {
    #[test]
    fn lifecycle_state_and_wake_mode_roundtrip_consistently(
        state in arb_lifecycle_state(),
        wake in arb_wake_mode(),
        bad_wake in "[a-z]{3,12}",
    ) {
        prop_assert!(LifecycleState::ALL.contains(&state));
        prop_assert!(!state.to_string().is_empty());

        let Ok(state_json) = serde_json::to_string(&state) else {
            return Err(TestCaseError::fail("LifecycleState serialize failed"));
        };
        let Ok(state_decoded) = serde_json::from_str::<LifecycleState>(&state_json) else {
            return Err(TestCaseError::fail("LifecycleState deserialize failed"));
        };
        prop_assert_eq!(state_decoded, state);

        let wake_str = wake.to_string();
        let Ok(parsed_wake) = WakeMode::from_str(&wake_str) else {
            return Err(TestCaseError::fail("WakeMode::from_str failed on Display output"));
        };
        prop_assert_eq!(parsed_wake, wake);

        if bad_wake != "connect" && bad_wake != "operator" {
            prop_assert!(WakeMode::from_str(&bad_wake).is_err());
        }
    }

    #[test]
    fn automated_actor_allowlist_is_disjoint_from_operator_actors(
        actor in "[a-z][a-z0-9_-]{1,24}",
    ) {
        prop_assert_eq!(AUTOMATED_TRANSITIONS.len(), 2);
        prop_assert!(is_automated_actor(WAKE_ON_CONNECT));
        prop_assert!(is_automated_actor(IDLE_CLOSE));
        prop_assert!(is_automated_actor(ADMIN_CREATE));
        prop_assert!(check_operator_actor(WAKE_ON_CONNECT).is_err());
        prop_assert!(check_operator_actor(IDLE_CLOSE).is_err());
        prop_assert!(check_operator_actor(ADMIN_CREATE).is_err());

        let expected_auto = actor == WAKE_ON_CONNECT || actor == IDLE_CLOSE || actor == ADMIN_CREATE;
        prop_assert_eq!(is_automated_actor(&actor), expected_auto);
        prop_assert_eq!(check_operator_actor(&actor).is_err(), expected_auto);
    }

    #[test]
    fn state_change_json_roundtrip_and_lifecycle_act_phrases_non_empty(
        at_secs in any::<u64>(),
        actor in "[a-z][a-z0-9_-]{1,20}",
        prior in arb_lifecycle_state(),
    ) {
        let change = StateChange {
            at_secs,
            actor,
            prior,
        };
        let Ok(json) = serde_json::to_string(&change) else {
            return Err(TestCaseError::fail("StateChange serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<StateChange>(&json) else {
            return Err(TestCaseError::fail("StateChange deserialize failed"));
        };
        prop_assert_eq!(decoded, change);

        for act in [
            LifecycleAct::Wake,
            LifecycleAct::Pause,
            LifecycleAct::Archive,
            LifecycleAct::Restore,
        ] {
            prop_assert!(!act.phrase().is_empty());
        }
    }

    #[test]
    fn empty_host_file_has_zero_census_and_canonical_paths(
        dir_seg in "[a-z][a-z0-9_-]{1,16}",
        world in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let root = PathBuf::from(format!("/tmp/id-worlds-host-{dir_seg}"));
        let file = HostFile::empty(&root);
        prop_assert_eq!(file.version, HOST_FILE_VERSION);
        prop_assert!(!file.snapshot_policy(&world).is_on());

        let host_path = HostFile::path_for(&root);
        prop_assert_eq!(
            host_path.file_name().and_then(|n| n.to_str()),
            Some(HOST_FILE_NAME)
        );
        prop_assert!(file.snapshot_root(&root).starts_with(&root));

        let census = census_of(&root, &file);
        prop_assert_eq!(census.live.worlds, 0);
        prop_assert_eq!(census.asleep.worlds, 0);
        prop_assert_eq!(census.archived.worlds, 0);
        prop_assert!(census.worlds.is_empty());
    }
}
