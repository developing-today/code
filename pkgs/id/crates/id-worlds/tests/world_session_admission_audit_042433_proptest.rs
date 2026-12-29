//! Property-based integration audit tests for `id_worlds::world_session::admission_http`
//! (`pkgs/id/crates/id-worlds/src/world_session/admission.rs`).
//!
//! Focuses on Ed25519 signed-request method/target binding, moderator RBAC
//! boundaries, admin-token length/refusal enforcement, pre-lease frame
//! rejection, and multi-verb lock/scope dry-run state-machine invariants.
//!
//! Refs #20785.

#![allow(missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::SigningKey;
use id_worlds::directory::{Actor, Level, Member, Refusal};
use id_worlds::directory_auth::{Signed, sign_request};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes, hex_encode};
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

fn now_unix_ms() -> u64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |dur| dur.as_millis());
    u64::try_from(millis).unwrap_or(u64::MAX)
}

fn signed_json(signed: &Signed) -> serde_json::Value {
    serde_json::json!({
        "key": signed.key,
        "at": signed.at,
        "nonce": signed.nonce,
        "signature": signed.signature,
    })
}

fn moderated_hub(
    world_name: &str,
    admin_secret: &str,
    key_seed: [u8; 32],
) -> Result<(WorldHub, SigningKey, String), TestCaseError> {
    let key = SigningKey::from_bytes(&key_seed);
    let moderator = hex_encode(&key.verifying_key().to_bytes());
    let mut core = WorldCore::new(world_name, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new: {err}")))?;
    core.directory_mut()
        .sign_up_keyed(&moderator, "Mo")
        .map_err(|err| TestCaseError::fail(format!("sign_up_keyed: {err}")))?;
    let (credential, _) = core
        .directory_mut()
        .sign_up("Founder")
        .map_err(|err| TestCaseError::fail(format!("sign_up: {err}")))?;
    let founder = core
        .directory()
        .account_for(&credential)
        .ok_or_else(|| TestCaseError::fail("founder account missing"))?;
    let (group, _) = core
        .directory_mut()
        .create_group(&founder, "staff", "", WorldScopes::GUEST)
        .map_err(|err| TestCaseError::fail(format!("create_group: {err}")))?;
    core.directory_mut()
        .set_member(
            Actor::Server,
            group,
            Member::Account {
                id: moderator.clone(),
            },
            Some(Level::Moderator),
        )
        .map_err(|err| TestCaseError::fail(format!("set_member: {err}")))?;
    let hub = WorldHub::single_named(
        world_name,
        WorldService::new(WorldHandle::spawn(core), Some(admin_secret.to_owned())),
    );
    Ok((hub, key, moderator))
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,12}"
}

fn arb_verb() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("speak"), Just("enter")]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn signed_moderator_tag_put_delete_idempotence_and_method_binding(
        world_name in arb_world_name(),
        key_byte in 1_u8..=250_u8,
        ops in prop::collection::vec(any::<bool>(), 1..8),
    ) {
        let rt = current_thread_rt()?;
        let (hub, key, moderator) = rt.block_on(async { moderated_hub(&world_name, "top-secret", [key_byte; 32]) })?;
        let target = format!("/world/{world_name}/tags/{moderator}/muted");
        let now = now_unix_ms();

        // Wrong HTTP method signature must always be refused before mutating state.
        let wrong_sig = sign_request(&key, "DELETE", &target, b"", now, "wrong-method")
            .map_err(|err| TestCaseError::fail(format!("sign_request: {err}")))?;
        let wrong_res = rt.block_on(admission_http(
            &hub,
            Some(&world_name),
            serde_json::json!({
                "type": "add_tag",
                "subject": moderator,
                "tag": "muted",
                "signed": signed_json(&wrong_sig),
            }),
        ));
        prop_assert!(matches!(wrong_res, Err(AdmissionHttpError::Refused(_))));

        // Valid PUT/DELETE sequences track carried & changed idempotently.
        let mut carried = false;
        for (idx, do_add) in ops.into_iter().enumerate() {
            let method = if do_add { "PUT" } else { "DELETE" };
            let frame_type = if do_add { "add_tag" } else { "remove_tag" };
            let nonce = format!("n-{idx}-{do_add}");
            let sig = sign_request(&key, method, &target, b"", now, &nonce)
                .map_err(|err| TestCaseError::fail(format!("sign_request: {err}")))?;
            let reply = rt
                .block_on(admission_http(
                    &hub,
                    Some(&world_name),
                    serde_json::json!({
                        "type": frame_type,
                        "subject": moderator,
                        "tag": "muted",
                        "signed": signed_json(&sig),
                    }),
                ))
                .map_err(|err| TestCaseError::fail(format!("admission_http failed: {err:?}")))?;
            prop_assert_eq!(reply["type"].as_str(), Some("tag"));
            prop_assert_eq!(reply["world"].as_str(), Some(world_name.as_str()));
            prop_assert_eq!(reply["carried"].as_bool(), Some(do_add));
            prop_assert_eq!(reply["changed"].as_bool(), Some(carried != do_add));
            carried = do_add;
        }
    }

    #[test]
    fn signed_moderator_cannot_edit_world_locks_over_http(
        world_name in arb_world_name(),
        key_byte in 1_u8..=250_u8,
        verb in arb_verb(),
    ) {
        let rt = current_thread_rt()?;
        let (hub, key, _) = rt.block_on(async { moderated_hub(&world_name, "top-secret", [key_byte; 32]) })?;
        let now = now_unix_ms();
        let target = format!("/world/{world_name}/locks/{verb}");
        let lock_val = serde_json::json!({"role": "moderator"});
        let body = serde_json::to_string(&lock_val)
            .map_err(|err| TestCaseError::fail(format!("serialize lock: {err}")))?;
        let sig = sign_request(&key, "PUT", &target, body.as_bytes(), now, "mod-lock")
            .map_err(|err| TestCaseError::fail(format!("sign_request: {err}")))?;
        let res = rt.block_on(admission_http(
            &hub,
            Some(&world_name),
            serde_json::json!({
                "type": "set_world_lock",
                "verb": verb,
                "lock": lock_val,
                "signed": signed_json(&sig),
            }),
        ));
        prop_assert!(matches!(res, Err(AdmissionHttpError::Refused(_))));
    }

    #[test]
    fn oversized_or_wrong_admin_token_without_signature_always_unauthenticated(
        world_name in arb_world_name(),
        bad_token in prop_oneof![
            "[a-zA-Z0-9_-]{0,24}".prop_filter("must not match secret", |s| s != "top-secret"),
            Just("z".repeat(MAX_ADMIN_TOKEN_BYTES + 1)),
        ],
    ) {
        let rt = current_thread_rt()?;
        let (hub, _, _) = rt.block_on(async { moderated_hub(&world_name, "top-secret", [9; 32]) })?;
        let res = rt.block_on(admission_http(
            &hub,
            Some(&world_name),
            serde_json::json!({
                "type": "get_world_locks",
                "admin_token": bad_token,
            }),
        ));
        match res {
            Err(AdmissionHttpError::Refused(err)) => {
                prop_assert!(
                    matches!(err.downcast_ref::<Refusal>(), Some(Refusal::Unauthenticated(_))),
                    "expected Refusal::Unauthenticated, got {err:#}"
                );
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Refused(Unauthenticated), got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn pre_lease_frame_rejection_precedes_world_lookup(
        missing_world in arb_world_name(),
        cap in "[a-z]{1,12}",
    ) {
        let rt = current_thread_rt()?;
        let (hub, _, _) = rt.block_on(async { moderated_hub("canonical-lobby", "top-secret", [5; 32]) })?;
        let res = rt.block_on(admission_http(
            &hub,
            Some(&missing_world),
            serde_json::json!({
                "type": "info",
                "capability": cap,
            }),
        ));
        prop_assert!(matches!(res, Err(AdmissionHttpError::Refused(_))));
    }

    #[test]
    fn multi_verb_lock_lifecycle_and_scope_dry_run_invariants(
        world_name in arb_world_name(),
        ops in prop::collection::vec((arb_verb(), any::<bool>()), 1..10),
        unknown_scope in "zz[a-z]{3,8}",
    ) {
        let rt = current_thread_rt()?;
        let (hub, _, moderator) = rt.block_on(async { moderated_hub(&world_name, "top-secret", [11; 32]) })?;

        let mut speak_ver = 0_u64;
        let mut enter_ver = 0_u64;

        for (verb, do_set) in ops {
            let slot = if verb == "speak" {
                &mut speak_ver
            } else {
                &mut enter_ver
            };
            if do_set {
                let reply = rt
                    .block_on(admission_http(
                        &hub,
                        Some(&world_name),
                        serde_json::json!({
                            "type": "set_world_lock",
                            "verb": verb,
                            "lock": {"scope": "builder"},
                            "admin_token": "top-secret",
                        }),
                    ))
                    .map_err(|err| TestCaseError::fail(format!("set_world_lock: {err:?}")))?;
                *slot = if *slot == 0 { 1 } else { *slot + 1 };
                prop_assert_eq!(reply["type"].as_str(), Some("world_lock"));
                prop_assert_eq!(reply["version"].as_u64(), Some(*slot));
            } else {
                let reply = rt
                    .block_on(admission_http(
                        &hub,
                        Some(&world_name),
                        serde_json::json!({
                            "type": "clear_world_lock",
                            "verb": verb,
                            "admin_token": "top-secret",
                        }),
                    ))
                    .map_err(|err| TestCaseError::fail(format!("clear_world_lock: {err:?}")))?;
                prop_assert_eq!(reply["type"].as_str(), Some("world_lock_cleared"));
                prop_assert_eq!(reply["cleared"].as_bool(), Some(*slot > 0));
                *slot = 0;
            }
        }

        // Set a builder-scope lock on enter and verify dry-run outcomes.
        let _ = rt
            .block_on(admission_http(
                &hub,
                Some(&world_name),
                serde_json::json!({
                    "type": "set_world_lock",
                    "verb": "enter",
                    "lock": {"scope": "builder"},
                    "admin_token": "top-secret",
                }),
            ))
            .map_err(|err| TestCaseError::fail(format!("set enter lock: {err:?}")))?;

        let denied = rt
            .block_on(admission_http(
                &hub,
                Some(&world_name),
                serde_json::json!({
                    "type": "test_world_lock",
                    "verb": "enter",
                    "subject": moderator,
                    "scopes": serde_json::Value::Null,
                    "admin_token": "top-secret",
                }),
            ))
            .map_err(|err| TestCaseError::fail(format!("test_world_lock none: {err:?}")))?;
        prop_assert_eq!(denied["locked"].as_bool(), Some(true));
        prop_assert_eq!(denied["admitted"].as_bool(), Some(false));

        let admitted = rt
            .block_on(admission_http(
                &hub,
                Some(&world_name),
                serde_json::json!({
                    "type": "test_world_lock",
                    "verb": "enter",
                    "subject": moderator,
                    "scopes": ["builder"],
                    "admin_token": "top-secret",
                }),
            ))
            .map_err(|err| TestCaseError::fail(format!("test_world_lock builder: {err:?}")))?;
        prop_assert_eq!(admitted["locked"].as_bool(), Some(true));
        prop_assert_eq!(admitted["admitted"].as_bool(), Some(true));

        let bad_scope = rt.block_on(admission_http(
            &hub,
            Some(&world_name),
            serde_json::json!({
                "type": "test_world_lock",
                "verb": "enter",
                "subject": moderator,
                "scopes": [unknown_scope],
                "admin_token": "top-secret",
            }),
        ));
        prop_assert!(matches!(bad_scope, Err(AdmissionHttpError::Refused(_))));
    }
}
