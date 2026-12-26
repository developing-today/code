//! Cross-module property-based tests for `creation_cap` and
//! `transport_suitability` (run `2026-12-25T01:58:29Z`, `Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger, CreationRequest,
    CreationRights, IssueError, Namespace, ObjectKind, SourceEvent,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn creation_rights_bits_and_grant_quota_conservation(
        raw_bits in 0u8..16u8,
        quota in 1u64..6u64,
        nonce_a in any::<u64>(),
        nonce_b in any::<u64>(),
        expires_at in 1_800_000_100u64..1_900_000_000u64,
    ) {
        let parsed = CreationRights::from_bits(raw_bits);
        if raw_bits <= CreationRights::ALL.bits() {
            prop_assert_eq!(parsed.map(CreationRights::bits), Some(raw_bits));
        } else {
            prop_assert_eq!(parsed, None);
        }

        let ns = Namespace::new("world.alpha");
        let kind = ObjectKind::new("note");
        prop_assert!(ns.is_ok());
        prop_assert!(kind.is_ok());
        if let (Ok(namespace), Ok(obj_kind)) = (ns, kind) {
            let mut kinds = BTreeSet::new();
            kinds.insert(obj_kind.clone());

            // Empty holder is refused.
            let bad = CreationCap::issue(CreationGrant {
                holder: String::new(),
                namespace: namespace.clone(),
                kinds: kinds.clone(),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce: nonce_a,
            });
            prop_assert_eq!(bad, Err(IssueError::EmptyHolder));

            let cap_a = CreationCap::issue(CreationGrant {
                holder: "app-1".to_string(),
                namespace: namespace.clone(),
                kinds: kinds.clone(),
                rights: CreationRights::OBJECTS,
                quota,
                expires_at,
                nonce: nonce_a,
            });
            let cap_b = CreationCap::issue(CreationGrant {
                holder: "app-1".to_string(),
                namespace: namespace.clone(),
                kinds,
                rights: CreationRights::OBJECTS,
                quota,
                expires_at,
                nonce: nonce_b,
            });
            prop_assert!(cap_a.is_ok());
            prop_assert!(cap_b.is_ok());
            if let (Ok(cap_a), Ok(cap_b)) = (cap_a, cap_b) {
                if nonce_a != nonce_b {
                    prop_assert_ne!(cap_a.grant, cap_b.grant);
                } else {
                    prop_assert_eq!(cap_a.grant, cap_b.grant);
                }

                let mut ledger = CreationLedger::new();
                let req = CreationRequest {
                    namespace: namespace.clone(),
                    kind: obj_kind.clone(),
                    act: CreationAct::Object,
                    source: SourceEvent::Bridge {
                        network: "irc".to_string(),
                        message_id: "m-1".to_string(),
                    },
                };

                // Unpermitted act (Link on OBJECTS-only cap) is denied without spending quota.
                let link_req = CreationRequest {
                    namespace,
                    kind: obj_kind,
                    act: CreationAct::Link,
                    source: req.source.clone(),
                };
                prop_assert!(matches!(
                    ledger.authorize(&cap_a, &link_req, expires_at - 10),
                    Err(CreationDenial::ActNotGranted(CreationAct::Link))
                ));
                prop_assert_eq!(ledger.used(&cap_a.grant), 0);

                // Authorizing up to quota succeeds with monotonic sequence 1..=quota.
                for step in 1..=quota {
                    let prov = ledger.authorize(&cap_a, &req, expires_at - 10);
                    prop_assert!(prov.is_ok());
                    if let Ok(p) = prov {
                        prop_assert_eq!(p.sequence, step);
                        prop_assert_eq!(p.digest(), p.digest());
                    }
                }
                prop_assert_eq!(ledger.used(&cap_a.grant), quota);

                // Next creation exhausts quota and records exactly one exhaustion event.
                prop_assert!(matches!(
                    ledger.authorize(&cap_a, &req, expires_at - 10),
                    Err(CreationDenial::QuotaExhausted(_))
                ));
                prop_assert_eq!(ledger.exhaustion_events().len(), 1);
            }
        }
    }

    #[test]
    fn transport_suitability_validation_and_preflight_blocking_tier(
        tick_hz in 0u32..1500u32,
        rtt_ms in 0u32..70_000u32,
        min_tier in 0u8..6u8,
        client_tier in 0u8..4u8,
    ) {
        let decl = TransportSuitability {
            latency_class: LatencyClass::Interactive,
            target_tick_hz: Some(tick_hz),
            max_comfortable_rtt_ms: Some(rtt_ms),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: false,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: None,
        };
        let valid = (1..=MAX_TICK_HZ).contains(&tick_hz)
            && (1..=MAX_COMFORTABLE_RTT_MS).contains(&rtt_ms)
            && min_tier <= MAX_CARRIER_TIER;
        prop_assert_eq!(decl.validate().is_ok(), valid);

        if valid {
            let client = ClientTransport {
                carrier: DeliveryCarrier::WebSocket,
                poll_interval_ms: None,
                rtt_ms: Some(rtt_ms.saturating_add(10)),
                carrier_tier: Some(client_tier),
            };
            let preflight = transport_preflight(&decl, &client);
            let expects_block = client_tier < min_tier;
            prop_assert_eq!(preflight.blocks(), expects_block);
            prop_assert!(
                preflight
                    .warnings
                    .iter()
                    .any(|w| w.kind == TransportWarningKind::RttAboveComfort)
            );
            prop_assert_eq!(
                preflight
                    .warnings
                    .iter()
                    .any(|w| w.kind == TransportWarningKind::BelowMinTier),
                expects_block
            );
        }
    }
}
