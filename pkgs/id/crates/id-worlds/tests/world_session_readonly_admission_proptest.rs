//! Property-based tests for `world_session::admission` and
//! `world_session::read_only` wire contracts via `admission_http` and
//! `run_session`.
//!
//! ABI scope: host-side native Rust property test exercising HTTP and session
//! admission lock/tag frames and auth refusal invariants in-process. Does not
//! export or invoke Wasm32 guest `plaza_*`
//! (`../../../examples/roc-world/ABI.md`), browser Wasm32 `web_*`
//! (`../../../examples/roc-web-wasm/ABI.md`), or native `x64musl` stdio
//! (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use std::collections::VecDeque;

use id_caps::admission_lock::{LockExpr, Verb};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    AdmissionHttpError, Inbound, SessionIo, WorldService, admission_http, run_session,
};
use proptest::prelude::*;

struct ScriptedIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
}

impl ScriptedIo {
    fn from_frames(frames: Vec<Inbound>) -> Self {
        Self {
            inbound: frames.into(),
            outbound: Vec::new(),
        }
    }
}

impl SessionIo for ScriptedIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.pop_front().unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        self.outbound.push(frame);
        true
    }
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop::sample::select(vec![
        Verb::Enter,
        Verb::Use,
        Verb::Speak,
        Verb::Build,
        Verb::Delegate,
    ])
}

fn tag_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{8,32}"
}

proptest! {
    #[test]
    fn prop_admission_http_rejects_non_admission_frames(
        frame_type in prop::sample::select(vec!["chat", "input", "records", "resize", "paste"]),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("adm-non-frame-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(
                handle.clone(),
                Some("secret-admin-token".to_owned()),
            ));

            let frame = serde_json::json!({
                "type": frame_type,
                "admin_token": "secret-admin-token"
            });
            let res = admission_http(&hub, None, frame).await;
            handle.shutdown().await?;

            anyhow::ensure!(matches!(res, Err(AdmissionHttpError::Refused(_))));
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_admission_http_rejects_wrong_or_missing_admin_token(
        real_token in token_strategy(),
        wrong_suffix in "[a-z]{1,6}",
        verb in verb_strategy(),
    ) {
        let wrong_token = format!("{real_token}-{wrong_suffix}");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("adm-auth-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(
                handle.clone(),
                Some(real_token),
            ));

            let missing = admission_http(
                &hub,
                None,
                serde_json::json!({ "type": "get_world_locks" }),
            )
            .await;
            anyhow::ensure!(matches!(missing, Err(AdmissionHttpError::Refused(_))));

            let wrong = admission_http(
                &hub,
                None,
                serde_json::json!({
                    "type": "clear_world_lock",
                    "verb": verb,
                    "admin_token": wrong_token
                }),
            )
            .await;
            anyhow::ensure!(matches!(wrong, Err(AdmissionHttpError::Refused(_))));

            handle.shutdown().await?;
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_admission_http_set_list_and_clear_lock_roundtrip(
        admin_token in token_strategy(),
        verb in verb_strategy(),
        tag in tag_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("adm-lock-rt-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(
                handle.clone(),
                Some(admin_token.clone()),
            ));

            let lock_expr = LockExpr::Not(Box::new(LockExpr::Tag(tag)));
            let lock_json = serde_json::to_value(&lock_expr)?;

            let set_reply = admission_http(
                &hub,
                None,
                serde_json::json!({
                    "type": "set_world_lock",
                    "verb": verb,
                    "lock": lock_json,
                    "admin_token": admin_token.clone()
                }),
            )
            .await
            .map_err(|e| anyhow::anyhow!("set_world_lock failed: {e:?}"))?;
            anyhow::ensure!(set_reply["version"] == 1);

            let list_reply = admission_http(
                &hub,
                None,
                serde_json::json!({
                    "type": "get_world_locks",
                    "admin_token": admin_token.clone()
                }),
            )
            .await
            .map_err(|e| anyhow::anyhow!("get_world_locks failed: {e:?}"))?;
            anyhow::ensure!(
                list_reply["locks"]
                    .as_array()
                    .is_some_and(|arr| arr.len() == 1)
            );

            let clear_reply = admission_http(
                &hub,
                None,
                serde_json::json!({
                    "type": "clear_world_lock",
                    "verb": verb,
                    "admin_token": admin_token
                }),
            )
            .await
            .map_err(|e| anyhow::anyhow!("clear_world_lock failed: {e:?}"))?;
            anyhow::ensure!(clear_reply["cleared"] == true);

            handle.shutdown().await?;
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_admission_http_add_and_remove_tag_idempotency(
        admin_token in token_strategy(),
        tag in tag_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let mut core = WorldCore::new("adm-tag-prop", WorldLimits::default())?;
            let (cred, _) = core.directory_mut().sign_up("Member")?;
            let Some(subject) = core.directory().account_for(&cred) else {
                anyhow::bail!("missing account_for after sign_up");
            };
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(
                handle.clone(),
                Some(admin_token.clone()),
            ));

            let add1 = admission_http(
                &hub,
                None,
                serde_json::json!({
                    "type": "add_tag",
                    "subject": subject.clone(),
                    "tag": tag.clone(),
                    "admin_token": admin_token.clone()
                }),
            )
            .await
            .map_err(|e| anyhow::anyhow!("add_tag 1 failed: {e:?}"))?;
            anyhow::ensure!(add1["carried"] == true && add1["changed"] == true);

            let add2 = admission_http(
                &hub,
                None,
                serde_json::json!({
                    "type": "add_tag",
                    "subject": subject.clone(),
                    "tag": tag.clone(),
                    "admin_token": admin_token.clone()
                }),
            )
            .await
            .map_err(|e| anyhow::anyhow!("add_tag 2 failed: {e:?}"))?;
            anyhow::ensure!(add2["carried"] == true && add2["changed"] == false);

            let rm1 = admission_http(
                &hub,
                None,
                serde_json::json!({
                    "type": "remove_tag",
                    "subject": subject,
                    "tag": tag,
                    "admin_token": admin_token
                }),
            )
            .await
            .map_err(|e| anyhow::anyhow!("remove_tag failed: {e:?}"))?;
            anyhow::ensure!(rm1["carried"] == false && rm1["changed"] == true);

            handle.shutdown().await?;
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_session_opening_get_world_locks_denies_invalid_admin_token(
        bad_token in token_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("adm-session-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(
                handle.clone(),
                Some("expected-distinct-admin-secret".to_owned()),
            ));

            let frame = serde_json::json!({
                "type": "get_world_locks",
                "admin_token": format!("wrong-{bad_token}")
            });
            let mut io = ScriptedIo::from_frames(vec![Inbound::Text(frame.to_string())]);
            run_session(&hub, &mut io).await;
            handle.shutdown().await?;

            anyhow::ensure!(!io.outbound.is_empty(), "expected error frame");
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])?;
            anyhow::ensure!(reply["type"] == "error");
            Ok(())
        });
        prop_assert!(result.is_ok());
    }
}
