//! Property-based integration tests for `id_worlds::world_session::admission_http`
//! (`pkgs/id/crates/id-worlds/src/world_session/admission.rs`).
//!
//! Focuses on public HTTP-carrier state-machine invariants across tag mutations,
//! multi-verb lock isolation, dry-run lock testing, and pre-lease frame rejection.

use id_worlds::directory::Refusal;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    AdmissionHttpError, MAX_ADMIN_TOKEN_BYTES, WorldService, admission_http,
};
use proptest::prelude::*;

fn current_thread_rt() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("build tokio runtime: {err}")))
}

fn single_world_hub_with_account(
    world_name: &str,
    admin_secret: &str,
    account_name: &str,
) -> Result<(WorldHub, String), TestCaseError> {
    let mut core = WorldCore::new(world_name, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
    let (credential, _) = core
        .directory_mut()
        .sign_up(account_name)
        .map_err(|err| TestCaseError::fail(format!("sign_up failed: {err}")))?;
    let account_id = core
        .directory()
        .account_for(&credential)
        .ok_or_else(|| TestCaseError::fail("signed-up credential missing account id"))?;
    let handle = WorldHandle::spawn(core);
    let hub = WorldHub::single_named(
        world_name,
        WorldService::new(handle, Some(admin_secret.to_owned())),
    );
    Ok((hub, account_id))
}

fn arb_verb() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("enter"), Just("speak")]
}

fn arb_tag() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,14}"
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Randomized add_tag / remove_tag transitions on an account must track
    /// `carried` and `changed` accurately and flip `test_world_lock` for a
    /// `{"not": {"tag": tag}}` lock in exact lockstep.
    #[test]
    fn admission_http_tag_state_machine_and_lock_test_parity(
        verb in arb_verb(),
        tag in arb_tag(),
        ops in prop::collection::vec(any::<bool>(), 1..10),
    ) {
        let rt = current_thread_rt()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async {
            let (hub, account_id) = single_world_hub_with_account("lobby", "secret", "Alice")?;

            let set_req = serde_json::json!({
                "type": "set_world_lock",
                "verb": verb,
                "lock": { "not": { "tag": tag } },
                "admin_token": "secret",
            });
            let set_res = admission_http(&hub, Some("lobby"), set_req)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_world_lock failed: {err:?}")))?;
            prop_assert_eq!(set_res["type"].as_str(), Some("world_lock"));
            prop_assert_eq!(set_res["version"].as_u64(), Some(1));

            let mut carried = false;
            for do_add in ops {
                let frame_type = if do_add { "add_tag" } else { "remove_tag" };
                let req = serde_json::json!({
                    "type": frame_type,
                    "subject": account_id,
                    "tag": tag,
                    "admin_token": "secret",
                });
                let reply = admission_http(&hub, Some("lobby"), req)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("{frame_type} failed: {err:?}")))?;

                let expected_changed = do_add != carried;
                carried = do_add;

                prop_assert_eq!(reply["type"].as_str(), Some("tag"));
                prop_assert_eq!(reply["carried"].as_bool(), Some(carried));
                prop_assert_eq!(reply["changed"].as_bool(), Some(expected_changed));

                let test_req = serde_json::json!({
                    "type": "test_world_lock",
                    "verb": verb,
                    "subject": account_id,
                    "admin_token": "secret",
                });
                let test_reply = admission_http(&hub, Some("lobby"), test_req)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("test_world_lock failed: {err:?}")))?;

                prop_assert_eq!(test_reply["type"].as_str(), Some("world_lock_test"));
                prop_assert_eq!(test_reply["locked"].as_bool(), Some(true));
                prop_assert_eq!(test_reply["admitted"].as_bool(), Some(!carried));
            }
            Ok(())
        });
        outcome?;
    }

    /// Setting and clearing locks on `"enter"` and `"speak"` must keep each
    /// verb's lock state independent in `get_world_locks`.
    #[test]
    fn admission_http_multi_verb_isolation(
        enter_tag in arb_tag(),
        speak_tag in arb_tag(),
        clear_enter_first in any::<bool>(),
    ) {
        let rt = current_thread_rt()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async {
            let (hub, _) = single_world_hub_with_account("lobby", "secret", "Bob")?;

            for (verb, tag) in [("enter", &enter_tag), ("speak", &speak_tag)] {
                let req = serde_json::json!({
                    "type": "set_world_lock",
                    "verb": verb,
                    "lock": { "not": { "tag": tag } },
                    "admin_token": "secret",
                });
                let res = admission_http(&hub, Some("lobby"), req)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("set {verb} failed: {err:?}")))?;
                prop_assert_eq!(res["version"].as_u64(), Some(1));
            }

            let list_req = serde_json::json!({
                "type": "get_world_locks",
                "admin_token": "secret",
            });
            let list_res = admission_http(&hub, Some("lobby"), list_req.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("get_world_locks failed: {err:?}")))?;
            let locks = list_res["locks"]
                .as_array()
                .ok_or_else(|| TestCaseError::fail("locks field is not an array"))?;
            prop_assert_eq!(locks.len(), 2);

            let (first_clear, remaining) = if clear_enter_first {
                ("enter", "speak")
            } else {
                ("speak", "enter")
            };
            let clear_req = serde_json::json!({
                "type": "clear_world_lock",
                "verb": first_clear,
                "admin_token": "secret",
            });
            let clear_res = admission_http(&hub, Some("lobby"), clear_req)
                .await
                .map_err(|err| TestCaseError::fail(format!("clear {first_clear} failed: {err:?}")))?;
            prop_assert_eq!(clear_res["cleared"].as_bool(), Some(true));

            let after_res = admission_http(&hub, Some("lobby"), list_req)
                .await
                .map_err(|err| TestCaseError::fail(format!("get_world_locks after clear failed: {err:?}")))?;
            let after_locks = after_res["locks"]
                .as_array()
                .ok_or_else(|| TestCaseError::fail("after locks field is not an array"))?;
            prop_assert_eq!(after_locks.len(), 1);
            prop_assert_eq!(after_locks[0]["verb"].as_str(), Some(remaining));
            Ok(())
        });
        outcome?;
    }

    /// Any admin token strictly longer than `MAX_ADMIN_TOKEN_BYTES` (even when
    /// prefixed with the valid admin secret) is refused as unauthenticated.
    #[test]
    fn admission_http_oversized_admin_token_is_unauthenticated(
        extra_len in 1_usize..=64,
        verb in arb_verb(),
    ) {
        let rt = current_thread_rt()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async {
            let (hub, _) = single_world_hub_with_account("lobby", "secret", "Carol")?;
            let mut oversized = "secret".to_owned();
            let target_len = MAX_ADMIN_TOKEN_BYTES + extra_len;
            while oversized.len() < target_len {
                oversized.push('a');
            }
            let req = serde_json::json!({
                "type": "clear_world_lock",
                "verb": verb,
                "admin_token": oversized,
            });
            match admission_http(&hub, Some("lobby"), req).await {
                Err(AdmissionHttpError::Refused(err)) => {
                    prop_assert!(
                        matches!(
                            err.downcast_ref::<Refusal>(),
                            Some(Refusal::Unauthenticated(_))
                        ),
                        "expected Unauthenticated refusal, got {err:#}"
                    );
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Refused(Unauthenticated), got {other:?}"
                    )));
                }
            }
            Ok(())
        });
        outcome?;
    }

    /// Malformed JSON objects or non-admission frame types are always rejected
    /// with `AdmissionHttpError::Refused` before leasing `world`, even when
    /// `world` does not exist on the hub.
    #[test]
    fn admission_http_rejects_malformed_or_non_admission_before_lease(
        unknown_world in arb_world_name().prop_filter("not lobby", |w| w != "lobby"),
        bad_type in "[a-z_]{1,16}".prop_filter("not an admission type", |t| {
            !matches!(
                t.as_str(),
                "set_world_lock"
                    | "clear_world_lock"
                    | "get_world_locks"
                    | "test_world_lock"
                    | "add_tag"
                    | "remove_tag"
            )
        }),
    ) {
        let rt = current_thread_rt()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async {
            let (hub, _) = single_world_hub_with_account("lobby", "secret", "Dave")?;
            let req = serde_json::json!({
                "type": bad_type,
                "admin_token": "secret",
            });
            let res = admission_http(&hub, Some(&unknown_world), req).await;
            prop_assert!(
                matches!(res, Err(AdmissionHttpError::Refused(_))),
                "expected pre-lease Refused, got {res:?}"
            );
            Ok(())
        });
        outcome?;
    }

    /// `test_world_lock` is a pure read-only dry run: calling it never mutates
    /// the active lock set returned by `get_world_locks`.
    #[test]
    fn admission_http_test_world_lock_is_read_only(
        verb in arb_verb(),
        tag in arb_tag(),
    ) {
        let rt = current_thread_rt()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async {
            let (hub, account_id) = single_world_hub_with_account("lobby", "secret", "Eve")?;
            let set_req = serde_json::json!({
                "type": "set_world_lock",
                "verb": verb,
                "lock": { "not": { "tag": tag } },
                "admin_token": "secret",
            });
            admission_http(&hub, Some("lobby"), set_req)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_world_lock failed: {err:?}")))?;

            let list_req = serde_json::json!({
                "type": "get_world_locks",
                "admin_token": "secret",
            });
            let before = admission_http(&hub, Some("lobby"), list_req.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("get_world_locks before failed: {err:?}")))?;

            let test_req = serde_json::json!({
                "type": "test_world_lock",
                "verb": verb,
                "subject": account_id,
                "admin_token": "secret",
            });
            let _ = admission_http(&hub, Some("lobby"), test_req)
                .await
                .map_err(|err| TestCaseError::fail(format!("test_world_lock failed: {err:?}")))?;

            let after = admission_http(&hub, Some("lobby"), list_req)
                .await
                .map_err(|err| TestCaseError::fail(format!("get_world_locks after failed: {err:?}")))?;
            prop_assert_eq!(before, after);
            Ok(())
        });
        outcome?;
    }
}
