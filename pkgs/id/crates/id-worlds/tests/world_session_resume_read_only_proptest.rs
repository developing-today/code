//! Property-based tests for `world_session::{resume, read_only}` covering
//! read-only carrier frame refusals, below-minimum carrier join rejection,
//! and unknown resume-token fallback (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::VecDeque;

use id_worlds::multi_transport::{CarrierKind, WorldJoinPolicy};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    Inbound, SessionConfig, SessionIo, WorldService, run_session, run_session_with,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct MockSessionIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
}

impl MockSessionIo {
    fn from_frames(frames: Vec<Value>) -> Self {
        let mut inbound: VecDeque<Inbound> = frames
            .into_iter()
            .map(|frame| Inbound::Text(frame.to_string()))
            .collect();
        inbound.push_back(Inbound::Closed);
        Self {
            inbound,
            outbound: Vec::new(),
        }
    }
}

impl SessionIo for MockSessionIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.pop_front().unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        self.outbound.push(frame);
        true
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn read_only_carrier_join_refuses_mutating_frames_with_named_error(
        mutating_type in prop_oneof![
            Just("chat"),
            Just("input"),
            Just("pointer"),
            Just("paste"),
            Just("add_tag"),
            Just("remove_tag"),
            Just("set_world_lock"),
            Just("clear_world_lock"),
        ],
        text in "[a-zA-Z0-9 ]{1,24}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let core = WorldCore::new("ro-carrier-prop", WorldLimits::default()).unwrap();
            let handle = WorldHandle::spawn(core);
            let (_participant, token) = handle.issue("reader", WorldScopes::JOIN.union(WorldScopes::INPUT)).await.unwrap();
            let hub = WorldHub::single(WorldService::new(handle, None));

            let mut io = MockSessionIo::from_frames(vec![
                json!({
                    "type": "join",
                    "capability": token.expose(),
                }),
                json!({
                    "type": mutating_type,
                    "text": text,
                }),
            ]);

            let config = SessionConfig {
                carrier: Some(CarrierKind::Gopher),
                join_policy: Some(WorldJoinPolicy {
                    min_join_carrier: CarrierKind::Https,
                    allow_read_only_below_min: true,
                }),
                ..SessionConfig::default()
            };

            run_session_with(&hub, &mut io, config).await;

            let parsed: Vec<Value> = io
                .outbound
                .iter()
                .map(|raw| serde_json::from_str::<Value>(raw).unwrap())
                .collect();
            let has_named_refusal = parsed.iter().any(|frame| {
                frame.get("type").and_then(Value::as_str) == Some("error")
                    && frame
                        .get("message")
                        .and_then(Value::as_str)
                        .is_some_and(|msg| {
                            msg.contains("read-only carrier session")
                                && msg.contains(mutating_type)
                        })
            });
            assert!(
                has_named_refusal,
                "expected read-only refusal naming {mutating_type}, got: {parsed:?}"
            );
        });
    }

    #[test]
    fn below_min_carrier_without_read_only_refuses_join_before_lease(
        fake_cap in "[a-zA-Z0-9_-]{8,32}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let core = WorldCore::new("ro-deny-prop", WorldLimits::default()).unwrap();
            let hub = WorldHub::single(WorldService::new(WorldHandle::spawn(core), None));

            let mut io = MockSessionIo::from_frames(vec![json!({
                "type": "join",
                "capability": fake_cap,
            })]);

            let config = SessionConfig {
                carrier: Some(CarrierKind::Gopher),
                join_policy: Some(WorldJoinPolicy {
                    min_join_carrier: CarrierKind::Https,
                    allow_read_only_below_min: false,
                }),
                ..SessionConfig::default()
            };

            run_session_with(&hub, &mut io, config).await;
            assert_eq!(io.outbound.len(), 1);
            let err: Value = serde_json::from_str(&io.outbound[0]).unwrap();
            assert_eq!(err.get("type").and_then(Value::as_str), Some("error"));
        });
    }

    #[test]
    fn join_with_unknown_resume_token_falls_back_cleanly_to_fresh_snapshot(
        resume_token in "[0-9a-f]{16,48}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let core = WorldCore::new("resume-fallback-prop", WorldLimits::default()).unwrap();
            let handle = WorldHandle::spawn(core);
            let (_participant, token) = handle.issue("resumer", WorldScopes::JOIN.union(WorldScopes::INPUT)).await.unwrap();
            let hub = WorldHub::single(WorldService::new(handle, None));

            let mut io = MockSessionIo::from_frames(vec![json!({
                "type": "join",
                "capability": token.expose(),
                "resume_token": resume_token,
            })]);

            run_session(&hub, &mut io).await;
            let parsed: Vec<Value> = io
                .outbound
                .iter()
                .map(|raw| serde_json::from_str::<Value>(raw).unwrap())
                .collect();
            // A successful join now opens with a `snapshot` frame (there
            // is no separate `joined` frame), and an unknown resume token
            // is dropped, so the fallback is a fresh snapshot.
            assert!(
                parsed
                    .iter()
                    .any(|frame| frame.get("type").and_then(Value::as_str) == Some("snapshot")),
                "expected snapshot frame on unknown resume_token fallback, got: {parsed:?}"
            );
        });
    }
}
