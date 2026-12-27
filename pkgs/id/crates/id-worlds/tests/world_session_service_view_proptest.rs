//! Property-based tests for `world_session/service.rs` and
//! `world_session/view.rs` (`id-worlds` Wave 32 audit, Refs #20785).
//!
//! Exercises `WorldService` admin authorization, bounded invites, schedules,
//! capability ceilings, execution profiles, presentation policies, replica
//! guardrails, and OTLP audit export, plus `run_session_with` view delivery,
//! viewport resize bounds, paste normalization, and `screen_subscribe`
//! validation backed by `world_session/view.rs`.

use std::collections::VecDeque;

use id_core::presentation_policy::PresentationPolicy;
use id_worlds::world::{
    Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_limits::WorldExecutionProfile;
use id_worlds::world_session::{
    INVITE_MAX_SECS, Inbound, InviteError, MAX_ADMIN_TOKEN_BYTES, SessionConfig, SessionIo,
    WorldService, run_session_with,
};
use proptest::prelude::*;

struct ScriptedIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
    authorized: bool,
}

impl ScriptedIo {
    fn new(frames: Vec<serde_json::Value>) -> Self {
        let inbound = frames
            .into_iter()
            .map(|v| Inbound::Text(v.to_string()))
            .collect();
        Self {
            inbound,
            outbound: Vec::new(),
            authorized: false,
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

    fn mark_authorized(&mut self) {
        self.authorized = true;
    }
}

struct BannerProgram {
    label: String,
}

impl WorldProgram for BannerProgram {
    fn view(&mut self, viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some(format!("{}:{}", self.label, viewer.display_name)))
    }

    fn layout(
        &mut self,
        viewer: &Participant,
        width: u16,
        height: u16,
    ) -> anyhow::Result<Option<String>> {
        Ok(Some(format!(
            "{}:{}@{}x{}",
            self.label, viewer.display_name, width, height
        )))
    }
}

fn spawn_service(name: &str, admin: Option<String>) -> Result<WorldService, TestCaseError> {
    let core = WorldCore::new(name, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
    let handle = WorldHandle::spawn(core);
    Ok(WorldService::new(handle, admin))
}

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{4,32}"
}

fn schedule_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `WorldService::authorize_admin` accepts only the exact configured secret,
    /// rejects mismatched/missing/oversized secrets with `Unauthorized`, and
    /// returns `Disabled` when no non-empty admin token is configured.
    #[test]
    fn authorize_admin_enforces_exact_match_and_bounds(
        secret in token_strategy(),
        wrong in token_strategy(),
    ) {
        prop_assume!(secret != wrong);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let service = spawn_service("svc-auth", Some(secret.clone()))?;
            prop_assert!(service.authorize_admin(Some(&secret)).is_ok());
            prop_assert!(matches!(
                service.authorize_admin(Some(&wrong)),
                Err(InviteError::Unauthorized)
            ));
            prop_assert!(matches!(
                service.authorize_admin(None),
                Err(InviteError::Unauthorized)
            ));

            let oversized = "x".repeat(MAX_ADMIN_TOKEN_BYTES + 1);
            prop_assert!(matches!(
                service.authorize_admin(Some(&oversized)),
                Err(InviteError::Unauthorized)
            ));

            let disabled = spawn_service("svc-disabled", None)?;
            prop_assert!(matches!(
                disabled.authorize_admin(Some(&secret)),
                Err(InviteError::Disabled)
            ));
            let empty_disabled = spawn_service("svc-empty-disabled", Some(String::new()))?;
            prop_assert!(matches!(
                empty_disabled.authorize_admin(Some("")),
                Err(InviteError::Disabled)
            ));
            Ok(())
        })?;
    }

    /// `WorldService::invite` / `invite_scoped` reject invalid bounds (`0` secs,
    /// `> INVITE_MAX_SECS`, `0` uses) and succeed for valid bounds, returning a
    /// non-empty bearer token.
    #[test]
    fn invite_bounds_and_scope_validation(
        secret in token_strategy(),
        display_name in "[A-Za-z][A-Za-z0-9 ]{1,18}",
        valid_secs in 1_u64..=INVITE_MAX_SECS,
        valid_uses in 1_u32..=50,
        excess_secs in 1_u64..=10_000,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let service = spawn_service("svc-invite", Some(secret.clone()))?;

            let zero_secs = service
                .invite(Some(&secret), display_name.clone(), Some(0), Some(valid_uses))
                .await;
            prop_assert!(matches!(zero_secs, Err(InviteError::InvalidBounds(_))));

            let too_long = service
                .invite(
                    Some(&secret),
                    display_name.clone(),
                    Some(INVITE_MAX_SECS.saturating_add(excess_secs)),
                    Some(valid_uses),
                )
                .await;
            prop_assert!(matches!(too_long, Err(InviteError::InvalidBounds(_))));

            let zero_uses = service
                .invite(Some(&secret), display_name.clone(), Some(valid_secs), Some(0))
                .await;
            prop_assert!(matches!(zero_uses, Err(InviteError::InvalidBounds(_))));

            let ok = service
                .invite_scoped(
                    Some(&secret),
                    display_name,
                    Some(valid_secs),
                    Some(valid_uses),
                    WorldScopes::GUEST,
                )
                .await
                .map_err(|err| TestCaseError::fail(format!("valid invite failed: {err:?}")))?;
            prop_assert!(!ok.capability.is_empty());
            prop_assert!(ok.participant_id > 0);
            Ok(())
        })?;
    }

    /// `WorldService` schedule, capability ceiling, execution profile,
    /// presentation policy, replica guardrail, and OTLP audit export maintain
    /// admin-gating and state-roundtrip invariants.
    #[test]
    fn service_admin_mutations_and_audit_export_invariants(
        secret in token_strategy(),
        sched_id in schedule_id_strategy(),
        at_ms_1 in 1_000_u64..=10_000_000,
        at_ms_2 in 10_000_001_u64..=20_000_000,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let service = spawn_service("svc-admin", Some(secret.clone()))?;

            // Schedules: set, replace, cancel, and idempotent cancel.
            prop_assert!(service.set_schedule(None, sched_id.clone(), at_ms_1).await.is_err());
            let map1 = service
                .set_schedule(Some(&secret), sched_id.clone(), at_ms_1)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_schedule 1 failed: {err}")))?;
            prop_assert_eq!(map1.get(&sched_id).copied(), Some(at_ms_1));

            let map2 = service
                .set_schedule(Some(&secret), sched_id.clone(), at_ms_2)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_schedule 2 failed: {err}")))?;
            prop_assert_eq!(map2.get(&sched_id).copied(), Some(at_ms_2));

            let map3 = service
                .cancel_schedule(Some(&secret), sched_id.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("cancel_schedule failed: {err}")))?;
            prop_assert!(!map3.contains_key(&sched_id));

            let map4 = service
                .cancel_schedule(Some(&secret), sched_id)
                .await
                .map_err(|err| TestCaseError::fail(format!("idempotent cancel failed: {err}")))?;
            prop_assert!(map4.is_empty());

            // Capability ceiling: empty ceiling succeeds with admin, fails without.
            prop_assert!(service.set_caps_ceiling(None, Vec::new()).await.is_err());
            let _report = service
                .set_caps_ceiling(Some(&secret), Vec::new())
                .await
                .map_err(|err| TestCaseError::fail(format!("set_caps_ceiling failed: {err}")))?;

            // Execution profile: default resolves and persists.
            prop_assert!(
                service
                    .set_execution_profile(None, WorldExecutionProfile::default())
                    .await
                    .is_err()
            );
            let update = service
                .set_execution_profile(Some(&secret), WorldExecutionProfile::default())
                .await
                .map_err(|err| {
                    TestCaseError::fail(format!("set_execution_profile failed: {err}"))
                })?;
            prop_assert_eq!(update.requested, WorldExecutionProfile::default());

            // Presentation policy: admin-gated set, public read roundtrips.
            let policy = PresentationPolicy::default();
            prop_assert!(service.set_presentation_policy(None, policy.clone()).await.is_err());
            let saved = service
                .set_presentation_policy(Some(&secret), policy.clone())
                .await
                .map_err(|err| {
                    TestCaseError::fail(format!("set_presentation_policy failed: {err}"))
                })?;
            let read_back = service
                .presentation_policy()
                .await
                .map_err(|err| TestCaseError::fail(format!("presentation_policy failed: {err}")))?;
            prop_assert_eq!(saved.clone(), policy);
            prop_assert_eq!(read_back, saved);

            // Writable handle cannot be attached as a member read replica.
            let writable_replica = spawn_service("svc-writable-replica", None)?;
            prop_assert!(service.clone().with_member_read_replica(writable_replica).is_err());

            // OTLP JSON export always produces a valid object containing `resourceLogs`.
            let otlp = service.audit_otlp_json();
            prop_assert!(otlp.get("resourceLogs").is_some_and(serde_json::Value::is_array));
            // `WorldService::audit_records` returns the crate-private
            // `AuditRecord` type, so the retained records are observed
            // through the public OTLP view of the same records instead.
            let log_records = otlp["resourceLogs"][0]["scopeLogs"][0]["logRecords"].as_array();
            prop_assert!(log_records.is_some());
            Ok(())
        })?;
    }

    /// Joined sessions running through `run_session_with` deliver initial
    /// `snapshot` + `view` frames from `world_session/view.rs`, accept valid
    /// `resize` dimensions (clamped to presentation max) while rejecting zero
    /// or out-of-range dimensions, and reject control-character `paste` frames.
    #[test]
    fn session_view_resize_and_paste_validation(
        secret in token_strategy(),
        label in "[a-zA-Z0-9_-]{1,16}",
        valid_w in 1_u16..=500,
        valid_h in 1_u16..=200,
        bad_w in 501_u16..=1000,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("svc-view", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn_with_program(
                core,
                Box::new(BannerProgram {
                    label: label.clone(),
                }),
            );
            let service = WorldService::new(handle, Some(secret.clone()));
            let invite = service
                .invite(Some(&secret), "Viewer".to_owned(), Some(60), None)
                .await
                .map_err(|err| TestCaseError::fail(format!("invite failed: {err:?}")))?;
            let hub = WorldHub::single(service);

            let mut io = ScriptedIo::new(vec![
                serde_json::json!({
                    "type": "join",
                    "capability": invite.capability,
                }),
                serde_json::json!({
                    "type": "resize",
                    "width": valid_w,
                    "height": valid_h,
                }),
                serde_json::json!({
                    "type": "resize",
                    "width": bad_w,
                    "height": valid_h,
                }),
                serde_json::json!({
                    "type": "paste",
                    "text": "bad\u{0007}bell",
                }),
            ]);
            run_session_with(&hub, &mut io, SessionConfig::default()).await;

            prop_assert!(io.authorized);
            let parsed: Vec<serde_json::Value> = io
                .outbound
                .iter()
                .filter_map(|raw| serde_json::from_str(raw).ok())
                .collect();
            prop_assert!(parsed.len() >= 4);

            let has_snapshot = parsed
                .iter()
                .any(|f| f.get("type").and_then(serde_json::Value::as_str) == Some("snapshot"));
            let view_count = parsed
                .iter()
                .filter(|f| f.get("type").and_then(serde_json::Value::as_str) == Some("view"))
                .count();
            let error_count = parsed
                .iter()
                .filter(|f| f.get("type").and_then(serde_json::Value::as_str) == Some("error"))
                .count();

            prop_assert!(has_snapshot);
            // Initial join view + valid resize view.
            prop_assert!(view_count >= 2);
            // Invalid resize (>500) + invalid paste (control char).
            prop_assert!(error_count >= 2);
            Ok(())
        })?;
    }

    /// `screen_subscribe` requires `agent_profile: true` at join; when enabled,
    /// valid region/event_classes subscriptions return `screen_subscription`
    /// while out-of-bounds regions or unknown event classes return `error`.
    #[test]
    fn screen_subscribe_validates_agent_profile_and_bounds(
        secret in token_strategy(),
        x in 0_u16..=400,
        y in 0_u16..=150,
        w in 1_u16..=100,
        h in 1_u16..=50,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("svc-agent-sub", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn_with_program(
                core,
                Box::new(BannerProgram {
                    label: "agent".to_owned(),
                }),
            );
            let service = WorldService::new(handle, Some(secret.clone()));
            let invite = service
                .invite(Some(&secret), "Agent".to_owned(), Some(60), None)
                .await
                .map_err(|err| TestCaseError::fail(format!("invite failed: {err:?}")))?;
            let hub = WorldHub::single(service);

            let mut io = ScriptedIo::new(vec![
                serde_json::json!({
                    "type": "join",
                    "capability": invite.capability,
                    "agent_profile": true,
                }),
                serde_json::json!({
                    "type": "screen_subscribe",
                    "region": {"x": x, "y": y, "width": w, "height": h},
                    "event_classes": ["chat_posted"],
                }),
                serde_json::json!({
                    "type": "screen_subscribe",
                    "region": {"x": 490, "y": 0, "width": 20, "height": 10},
                }),
                serde_json::json!({
                    "type": "screen_subscribe",
                    "event_classes": ["not_a_real_class"],
                }),
            ]);
            run_session_with(&hub, &mut io, SessionConfig::default()).await;

            let parsed: Vec<serde_json::Value> = io
                .outbound
                .iter()
                .filter_map(|raw| serde_json::from_str(raw).ok())
                .collect();
            let sub_acks = parsed
                .iter()
                .filter(|f| {
                    f.get("type").and_then(serde_json::Value::as_str)
                        == Some("screen_subscription")
                })
                .count();
            let errs = parsed
                .iter()
                .filter(|f| f.get("type").and_then(serde_json::Value::as_str) == Some("error"))
                .count();

            prop_assert_eq!(sub_acks, 1);
            prop_assert_eq!(errs, 2);
            Ok(())
        })?;
    }
}
