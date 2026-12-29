//! Property-based tests for `world_session/records_query.rs` and
//! `world_session/signing.rs` (`id-worlds` Wave 33 audit, Refs #20785).
//!
//! Exercises `module_hash`, `module_signing_message`, and `secret_eq`, plus
//! session-level `records` prefix pagination, `selected_records` budget/order/
//! validation invariants, and `records_ticket` refusal without a records store
//! under default crate features.

use std::collections::{BTreeMap, VecDeque};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldProgram};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    Inbound, SessionConfig, SessionIo, WorldService, module_hash, module_signing_message,
    run_session_with, secret_eq,
};
use proptest::prelude::*;

struct ScriptedIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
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

struct StaticRecordsProgram {
    records_json: String,
}

impl WorldProgram for StaticRecordsProgram {
    fn records(&mut self) -> anyhow::Result<Option<String>> {
        Ok(Some(self.records_json.clone()))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `module_signing_message` always produces the exact 36-byte domain prefix
    /// followed by the 32-byte BLAKE3 digest of `wasm`, and flipping any bit
    /// changes both `module_signing_message` and `module_hash`.
    #[test]
    fn module_signing_message_and_hash_invariants(
        wasm in proptest::collection::vec(any::<u8>(), 1..512),
        flip_pos in any::<usize>(),
    ) {
        let prefix = b"developing-today/id-world-module/v1\0";
        let msg = module_signing_message(&wasm);
        prop_assert_eq!(msg.len(), prefix.len() + 32);
        prop_assert!(msg.starts_with(prefix));
        let blake3_digest = blake3::hash(&wasm);
        prop_assert_eq!(&msg[prefix.len()..], blake3_digest.as_bytes());

        let hash = module_hash(&wasm);
        prop_assert!(!hash.is_empty());
        prop_assert_eq!(hash.clone(), module_hash(&wasm));

        let mut mutated = wasm;
        let idx = flip_pos % mutated.len();
        mutated[idx] ^= 0x80;
        prop_assert_ne!(msg, module_signing_message(&mutated));
        prop_assert_ne!(hash, module_hash(&mutated));
    }

    /// `secret_eq` matches standard slice equality across arbitrary inputs and
    /// is reflexive and symmetric.
    #[test]
    fn secret_eq_matches_slice_equality(
        a in proptest::collection::vec(any::<u8>(), 0..128),
        b in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));
        prop_assert!(secret_eq(&a, &a));
    }

    /// `records` prefix queries return only matching keys, `selected_records`
    /// preserves request order with exact `granted`/`missing`/`over_budget`
    /// statuses, rejects empty/duplicate/over-limit requests, and
    /// `records_ticket` returns an error when no `RecordsStore` is configured.
    #[test]
    fn records_and_selected_records_session_invariants(
        prefix_val in 1_u64..=1000,
        other_val in 1_u64..=1000,
        request_id in 1_u64..=1_000_000,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let mut map = BTreeMap::new();
            map.insert("alpha/1".to_owned(), serde_json::json!(prefix_val));
            map.insert("alpha/2".to_owned(), serde_json::json!(prefix_val + 1));
            map.insert("beta/1".to_owned(), serde_json::json!(other_val));
            let records_json = serde_json::to_string(&map)
                .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;

            let core = WorldCore::new("svc-records", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn_with_program(
                core,
                Box::new(StaticRecordsProgram { records_json }),
            );
            let secret = "admin-records-secret".to_owned();
            let service = WorldService::new(handle, Some(secret.clone()));
            let invite = service
                .invite(Some(&secret), "Reader".to_owned(), Some(60), None)
                .await
                .map_err(|err| TestCaseError::fail(format!("invite failed: {err:?}")))?;
            let hub = WorldHub::single(service);

            // Record query frames now carry the session capability, and
            // `selected_records` uses the camelCase wire names
            // (`requestId`, `maxObjects`, `maxBytes`).
            let cap = invite.capability.clone();
            let mut io = ScriptedIo::new(vec![
                serde_json::json!({
                    "type": "join",
                    "capability": invite.capability,
                }),
                // Prefix query: should only return alpha/* keys.
                serde_json::json!({
                    "type": "records",
                    "capability": cap,
                    "prefix": "alpha/",
                }),
                // Selected records with maxObjects = 1: first present is granted,
                // missing is missing, second present is over_budget.
                serde_json::json!({
                    "type": "selected_records",
                    "capability": cap,
                    "ids": ["alpha/1", "missing/key", "alpha/2"],
                    "maxObjects": 1,
                    "maxBytes": 4096,
                    "requestId": request_id,
                }),
                // Invalid: empty ids.
                serde_json::json!({
                    "type": "selected_records",
                    "capability": cap,
                    "ids": [],
                    "maxObjects": 1,
                    "maxBytes": 1024,
                    "requestId": request_id + 1,
                }),
                // Invalid: duplicate ids.
                serde_json::json!({
                    "type": "selected_records",
                    "capability": cap,
                    "ids": ["alpha/1", "alpha/1"],
                    "maxObjects": 2,
                    "maxBytes": 1024,
                    "requestId": request_id + 2,
                }),
                // Invalid: requestId exceeds JS safe-integer max.
                serde_json::json!({
                    "type": "selected_records",
                    "capability": cap,
                    "ids": ["alpha/1"],
                    "maxObjects": 1,
                    "maxBytes": 1024,
                    "requestId": 9_007_199_254_740_992_u64,
                }),
                // No RecordsStore attached -> error.
                serde_json::json!({
                    "type": "records_ticket",
                    "capability": cap,
                }),
            ]);
            run_session_with(&hub, &mut io, SessionConfig::default()).await;

            let parsed: Vec<serde_json::Value> = io
                .outbound
                .iter()
                .filter_map(|raw| serde_json::from_str(raw).ok())
                .collect();

            // Verify prefix records response.
            let rec_frame = parsed
                .iter()
                .find(|f| f.get("type").and_then(serde_json::Value::as_str) == Some("records"))
                .ok_or_else(|| TestCaseError::fail("missing records frame"))?;
            let rec_obj = rec_frame
                .get("records")
                .and_then(serde_json::Value::as_object)
                .ok_or_else(|| TestCaseError::fail("records field not an object"))?;
            prop_assert_eq!(rec_obj.len(), 2);
            prop_assert!(rec_obj.contains_key("alpha/1"));
            prop_assert!(rec_obj.contains_key("alpha/2"));
            prop_assert!(!rec_obj.contains_key("beta/1"));

            // Verify selected_records response.
            let sel_frame = parsed
                .iter()
                .find(|f| {
                    f.get("type").and_then(serde_json::Value::as_str) == Some("selected_records")
                })
                .ok_or_else(|| TestCaseError::fail("missing selected_records frame"))?;
            prop_assert_eq!(
                sel_frame.get("requestId").and_then(serde_json::Value::as_u64),
                Some(request_id)
            );
            let selection = sel_frame
                .get("selection")
                .and_then(serde_json::Value::as_array)
                .ok_or_else(|| TestCaseError::fail("selection not an array"))?;
            prop_assert_eq!(selection.len(), 3);
            prop_assert_eq!(
                selection[0].get("status").and_then(serde_json::Value::as_str),
                Some("granted")
            );
            prop_assert_eq!(
                selection[1].get("status").and_then(serde_json::Value::as_str),
                Some("missing")
            );
            prop_assert_eq!(
                selection[2].get("status").and_then(serde_json::Value::as_str),
                Some("over_budget")
            );

            // 3 invalid selected_records + 1 records_ticket = 4 error frames.
            let err_count = parsed
                .iter()
                .filter(|f| f.get("type").and_then(serde_json::Value::as_str) == Some("error"))
                .count();
            prop_assert_eq!(err_count, 4);
            Ok(())
        })?;
    }
}
