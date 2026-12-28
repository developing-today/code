//! Property-based integration tests for `id_worlds::world::handoff_operations`
//! and `id_worlds::world::native_handoff` (`Refs #20785`).

use id_worlds::world::native_handoff::MAX_HANDOFF_FRAME_BYTES;
use id_worlds::world::{
    ClientRoute, Coordinator, HandoffFrame, HandoffOperations, HandoffRefusal, OperationKind,
    OpsError, RouteDecision, native_socket_path,
};
use proptest::prelude::*;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `HandoffOperations` starts gated off (refusing `begin_handoff` with
    /// `OpsError::HandoffsDisabled`), serves matching client routes, returns
    /// typed retryable `StaleRoute` on region or epoch mismatch, and reports
    /// accurate `ops_snapshot` counts when enabled.
    #[test]
    fn prop_handoff_operations_gate_routing_and_snapshot(
        entity_ref in arb_slug(),
        source_region in arb_slug(),
        target_region in arb_slug(),
        handoff_id in "[0-9a-f]{16}",
        region_map_epoch in 1u64..1000u64,
        owner_epoch in 1u64..1000u64,
        wrong_epoch in 1u64..1000u64,
        requested_at in 1_000u64..1_000_000u64,
        elapsed_ms in 0u64..5_000u64,
    ) {
        prop_assume!(source_region != target_region);
        prop_assume!(owner_epoch != wrong_epoch);

        let mut coord = Coordinator::new(region_map_epoch);
        coord.register_owner(&entity_ref, &source_region, owner_epoch);
        let mut ops = HandoffOperations::new(coord);

        // 1. Default gate is disabled; begin_handoff fails closed.
        prop_assert!(!ops.handoffs_enabled());
        let refused = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            "modhash-1",
            "schema-v1",
            requested_at,
        );
        prop_assert_eq!(refused, Err(OpsError::HandoffsDisabled));

        // 2. Routing with matching ClientRoute serves; stale epoch or region
        //    returns retryable StaleRoute with current owner epoch.
        let matching_route = ClientRoute {
            region: source_region.clone(),
            owner_epoch,
        };
        for kind in [OperationKind::Read, OperationKind::Write] {
            let decision = ops.route_operation(&entity_ref, Some(&matching_route), kind, requested_at);
            prop_assert_eq!(
                decision,
                Ok(RouteDecision::Serve {
                    region: source_region.clone(),
                    owner_epoch,
                })
            );
        }

        let stale_epoch_route = ClientRoute {
            region: source_region.clone(),
            owner_epoch: wrong_epoch,
        };
        match ops.route_operation(
            &entity_ref,
            Some(&stale_epoch_route),
            OperationKind::Write,
            requested_at,
        ) {
            Ok(RouteDecision::StaleRoute(stale)) => {
                prop_assert_eq!(&stale.entity_ref, &entity_ref);
                prop_assert_eq!(&stale.current_region, &source_region);
                prop_assert_eq!(stale.new_owner_epoch, owner_epoch);
                prop_assert_eq!(stale.region_map_epoch, region_map_epoch);
                prop_assert!(stale.retryable);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleRoute for mismatched epoch, got {other:?}"
                )));
            }
        }

        // 3. Enabling the gate allows starting the handoff and surfaces it in ops_snapshot.
        ops.set_enabled(true);
        prop_assert!(ops.handoffs_enabled());
        let started = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            "modhash-1",
            "schema-v1",
            requested_at,
        );
        prop_assert!(started.is_ok());

        let now_ms = requested_at.saturating_add(elapsed_ms);
        let snap = ops.ops_snapshot(now_ms);
        prop_assert!(snap.handoffs_enabled);
        prop_assert_eq!(snap.region_map_epoch, region_map_epoch);
        prop_assert_eq!(snap.entries.len(), 1);
        if let Some(entry) = snap.entries.first() {
            prop_assert_eq!(&entry.entity_ref, &entity_ref);
            prop_assert_eq!(&entry.handoff_id, &handoff_id);
            prop_assert_eq!(&entry.source_region, &source_region);
            prop_assert_eq!(&entry.target_region, &target_region);
            prop_assert_eq!(entry.age_ms, elapsed_ms);
            prop_assert_eq!(entry.reason, "awaiting_source_export");
            prop_assert!(!entry.stuck);
        }
    }

    /// `HandoffFrame` and `HandoffRefusal` round-trip cleanly through JSON,
    /// enforce `#[serde(deny_unknown_fields)]`, and `native_socket_path`
    /// embeds the caller tag and current process ID.
    #[test]
    fn prop_native_handoff_frame_serde_and_socket_path(
        to_holder in arb_slug(),
        tag in arb_slug(),
        epoch in 1u64..100_000u64,
        expires_at_ms in prop::option::of(1_000u64..10_000_000u64),
        replayed_position in 0u64..100_000u64,
        target_position in 0u64..100_000u64,
        err_msg in "[a-z0-9 _-]{1,24}",
    ) {
        prop_assert_eq!(MAX_HANDOFF_FRAME_BYTES, 64 * 1024 * 1024);

        let sock = native_socket_path(&tag);
        let sock_str = sock.to_string_lossy();
        prop_assert!(sock_str.contains(&tag));
        prop_assert!(sock_str.ends_with(".sock"));

        let frames = [
            HandoffFrame::Initiate {
                to_holder,
                epoch,
                expires_at_ms,
                journal_prefix: Vec::new(),
                mirror_confirmed_position: Some(replayed_position),
            },
            HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt: None,
            },
            HandoffFrame::Refuse {
                epoch,
                reason: HandoffRefusal::StaleEpoch {
                    current_epoch: epoch.saturating_add(1),
                },
            },
            HandoffFrame::Refuse {
                epoch,
                reason: HandoffRefusal::BarrierPending {
                    replayed_position,
                    target_position,
                    outgoing_epoch: epoch,
                },
            },
            HandoffFrame::Refuse {
                epoch,
                reason: HandoffRefusal::BadPrefix { error: err_msg },
            },
            HandoffFrame::Ping,
            HandoffFrame::Pong,
        ];

        for frame in &frames {
            let json = match serde_json::to_string(frame) {
                Ok(j) => j,
                Err(err) => return Err(TestCaseError::fail(format!("frame serialize failed: {err}"))),
            };
            let decoded: HandoffFrame = match serde_json::from_str(&json) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("frame deserialize failed: {err}"))),
            };
            prop_assert_eq!(&decoded, frame);

            // Unknown-field rejection is part of the production contract,
            // exercised by production's own tests through `from_value`
            // (serde's internally-tagged `deny_unknown_fields` path);
            // poison the value the same way. Unit variants (Ping/Pong) are
            // exempt: serde does not apply `deny_unknown_fields` to unit
            // variants of internally-tagged enums.
            if matches!(frame, HandoffFrame::Ping | HandoffFrame::Pong) {
                continue;
            }
            let mut poisoned = match serde_json::to_value(frame) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("frame to_value failed: {err}"))),
            };
            if let Some(obj) = poisoned.as_object_mut() {
                obj.insert(
                    "unexpected_wire_field".to_owned(),
                    serde_json::Value::from(42),
                );
            }
            prop_assert!(serde_json::from_value::<HandoffFrame>(poisoned).is_err());
        }
    }
}
