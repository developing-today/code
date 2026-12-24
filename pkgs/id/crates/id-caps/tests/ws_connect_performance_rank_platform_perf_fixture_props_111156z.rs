//! Property-based tests for `ws_connect`, `performance_rank`, and `platform_performance_fixture`.
//!
//! Covers `ws.connect` / `net.connect` / `ws.send` / `net.send` contract validation
//! and allowlist matching, `PerformanceRank` monotonicity and `PetnameTrust` shield
//! table invariants, and `EcsWorkloadFixture` validation, digest determinism, and
//! deterministic batch checksum execution.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_performance_fixture::{
    EcsWorkloadFixture, PerformanceFixtureError,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS, NetProtocol,
    WsPayload, check_negotiated_protocol, net_entry_admits, validate_net_close,
    validate_net_connect, validate_net_send, validate_ws_close, validate_ws_connect,
    validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

proptest! {
    #[test]
    fn ws_and_net_connect_send_close_invariants(
        host_label in "[a-z][a-z0-9]{1,12}",
        port in 1u16..=65535u16,
        proto in "[a-z][a-z0-9._-]{1,16}",
        max_msg in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        socket_id in any::<u64>(),
        payload_text in "[A-Za-z0-9 ]{0,128}",
    ) {
        let host = format!("{host_label}.example.com");
        let wss_url = format!("wss://{host}/socket");

        // Valid wss URL and defaults.
        prop_assert_eq!(validate_ws_url(&wss_url), Some(host.clone()));
        prop_assert!(ws_entry_admits(&host, &wss_url));
        prop_assert!(!ws_entry_admits("other.example.org", &wss_url));

        // Credentials, fragments, and non-ws schemes are refused.
        prop_assert_eq!(validate_ws_url(&format!("wss://user:pass@{host}/socket")), None);
        prop_assert_eq!(validate_ws_url(&format!("wss://{host}/socket#frag")), None);
        prop_assert_eq!(validate_ws_url(&format!("https://{host}/socket")), None);

        let default_ws = validate_ws_connect(&serde_json::json!({ "url": wss_url })).unwrap();
        prop_assert_eq!(default_ws.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        prop_assert_eq!(default_ws.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);

        let custom_ws = validate_ws_connect(&serde_json::json!({
            "url": wss_url,
            "protocols": [proto.clone()],
            "max_message_bytes": max_msg,
            "idle_timeout_ms": idle_ms,
        }))
        .unwrap();
        prop_assert_eq!(custom_ws.host, host.clone());
        prop_assert_eq!(custom_ws.protocols, vec![proto.clone()]);
        prop_assert_eq!(custom_ws.max_message_bytes, max_msg);
        prop_assert_eq!(custom_ws.idle_timeout_ms, idle_ms);

        // Duplicate protocols and out-of-range caps/timeouts are refused.
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": wss_url,
            "protocols": [proto.clone(), proto.clone()],
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": wss_url,
            "max_message_bytes": 0u32,
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": wss_url,
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        })).is_err(), "condition must hold");

        // Negotiated subprotocol check.
        prop_assert_eq!(check_negotiated_protocol(&[proto.clone()], None).unwrap(), None);
        prop_assert_eq!(
            check_negotiated_protocol(&[proto.clone()], Some(&proto)).unwrap(),
            Some(proto.clone())
        );
        prop_assert!(check_negotiated_protocol(&[proto], Some("unoffered-proto")).is_err());

        // net.connect requires explicit host:port allowlist entry.
        let net = validate_net_connect(&serde_json::json!({
            "host": host,
            "port": u32::from(port),
            "protocol": "tcp",
        }))
        .unwrap();
        prop_assert_eq!(net.protocol, NetProtocol::Tcp);
        prop_assert_eq!(net.port, port);
        prop_assert!(net_entry_admits(&format!("{host}:{port}"), &net), "condition must hold");
        prop_assert!(!net_entry_admits(&host, &net));
        prop_assert!(validate_net_connect(&serde_json::json!({ "host": host, "port": 0u32 })).is_err(), "condition must hold");

        // ws.send requires exactly one of text or data.
        let sent = validate_ws_send(&serde_json::json!({
            "socket": socket_id,
            "text": payload_text,
        }))
        .unwrap();
        prop_assert_eq!(sent.socket, socket_id);
        prop_assert_eq!(sent.payload, WsPayload::Text(payload_text));
        prop_assert!(validate_ws_send(&serde_json::json!({ "socket": socket_id })).is_err(), "condition must hold");
        prop_assert!(validate_ws_send(&serde_json::json!({
            "socket": socket_id,
            "text": "a",
            "data": "YQ==",
        })).is_err(), "condition must hold");

        // net.send & close bounds.
        let (sock, data) = validate_net_send(&serde_json::json!({
            "socket": socket_id,
            "data": "AQID",
        }))
        .unwrap();
        prop_assert_eq!(sock, socket_id);
        prop_assert_eq!(data, "AQID");
        let overlong_b64 = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
        prop_assert!(validate_net_send(&serde_json::json!({
            "socket": socket_id,
            "data": overlong_b64,
        })).is_err(), "condition must hold");
        prop_assert_eq!(validate_ws_close(&serde_json::json!({ "socket": socket_id })).unwrap(), socket_id);
        prop_assert_eq!(validate_net_close(&serde_json::json!({ "socket": socket_id })).unwrap(), socket_id);
    }

    #[test]
    fn performance_rank_monotonicity_and_shield_table(
        mem_a in 0u64..(8u64 << 30),
        fuel_a in 0u64..10_000_000u64,
        blob_a in 0u64..(1u64 << 30),
        media_a in 0u64..50_000u64,
        d_mem in 0u64..(1u64 << 28),
        d_fuel in 0u64..100_000u64,
        d_blob in 0u64..(1u64 << 26),
        d_media in 0u64..1_000u64,
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let m_a = PerformanceMeasurement {
            wasm_memory_bytes: mem_a,
            per_tick_fuel: fuel_a,
            blob_download_bytes: blob_a,
            media_complexity: media_a,
        };
        let m_b = PerformanceMeasurement {
            wasm_memory_bytes: mem_a.saturating_add(d_mem),
            per_tick_fuel: fuel_a.saturating_add(d_fuel),
            blob_download_bytes: blob_a.saturating_add(d_blob),
            media_complexity: media_a.saturating_add(d_media),
        };

        // Rank is monotonic: increasing any dimension never improves the rank.
        let r_a = classify(&m_a);
        let r_b = classify(&m_b);
        prop_assert!(r_a <= r_b);

        // Shield decision matches classify + shield_action and obeys the trust table.
        let dec = shield_decision(&m_a, minimum, trust);
        prop_assert_eq!(dec.rank, r_a);
        prop_assert_eq!(dec.minimum, minimum);
        prop_assert_eq!(dec.trust, trust);
        prop_assert_eq!(dec.action, shield_action(r_a, minimum, trust));
        if r_a <= minimum {
            prop_assert_eq!(dec.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(dec.action, expected);
        }
    }

    #[test]
    fn platform_performance_fixture_determinism_and_overflow_guards(
        entity_count in 1u64..=64u64,
        updates_per_batch in 1u64..=32u64,
    ) {
        // Zero work is rejected.
        prop_assert_eq!(EcsWorkloadFixture::new(0, updates_per_batch), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(entity_count, 0), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fixture = EcsWorkloadFixture::new(entity_count, updates_per_batch).unwrap();
        prop_assert_eq!(fixture.entity_count(), entity_count);
        prop_assert_eq!(fixture.updates_per_batch(), updates_per_batch);
        prop_assert_eq!(
            fixture.update_operations_per_batch(),
            entity_count * updates_per_batch
        );

        // Digest is deterministic 64-hex SHA-256 and distinguishes different parameters.
        let d1 = fixture.digest();
        let d2 = fixture.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_hexdigit()));

        let other = EcsWorkloadFixture::new(entity_count, updates_per_batch + 1).unwrap();
        prop_assert_ne!(d1, other.digest());

        // Batch checksum is deterministic and equals the closed-form sum of positions.
        let c1 = fixture.run_batch().unwrap();
        let c2 = fixture.run_batch().unwrap();
        prop_assert_eq!(c1, c2);
        let expected: u64 = (0..entity_count).fold(0u64, |acc, id| {
            let vel = (id % 17) + 1;
            acc.wrapping_add(id.wrapping_add(updates_per_batch.wrapping_mul(vel)))
        });
        prop_assert_eq!(c1, expected);
    }
}
