//! Property-based tests for `id_caps::population_budget` and `id_caps::ws_connect`.
//!
//! Covers `StandingPopulation` admission/idempotency/cap/over-cap/release
//! invariants, `EventMeter` aligned-window charging/exhaustion/pruning,
//! `PopulationPolicy::validate`, and `ws_connect` / `net.connect` / `ws.send`
//! / `net.send` / `ws.close` / `net.close` validation and allowlist contracts.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, ExhaustionNotice, MAX_WINDOW_SECS, PolicyError,
    PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::{CapError, MAX_NAME_BYTES};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MIN_WS_IDLE_TIMEOUT_MS, NetProtocol, WsPayload, check_negotiated_protocol, net_entry_admits,
    validate_net_close, validate_net_connect, validate_net_send, validate_ws_close,
    validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn prop_standing_population_admit_idempotent_cap_and_release(
        cap in 0u32..8,
        key_ids in prop::collection::vec(0u8..16, 1..24),
        lowered_cap in 0u32..4,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("agent".to_owned(), cap);
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.cap("agent"), Some(cap));
        prop_assert_eq!(policy.cap("other"), None);

        let mut pop = StandingPopulation::new();
        let mut admitted_set = BTreeSet::new();

        for id in &key_ids {
            let key = format!("key-{id}");
            let already = admitted_set.contains(&key);
            let res = pop.admit(&policy, "agent", &key);
            if already {
                prop_assert_eq!(res, Ok(()));
            } else if admitted_set.len() < usize::try_from(cap).unwrap_or(usize::MAX) {
                prop_assert_eq!(res, Ok(()));
                admitted_set.insert(key.clone());
            } else {
                prop_assert_eq!(
                    res,
                    Err(PopulationRefusal::CapReached {
                        role: "agent".to_owned(),
                        cap,
                    })
                );
            }
            prop_assert_eq!(pop.count("agent"), admitted_set.len());
            prop_assert_eq!(pop.total_members(), admitted_set.len());
            prop_assert_eq!(pop.contains("agent", &key), admitted_set.contains(&key));
            let expected_rem = usize::try_from(cap)
                .unwrap_or(usize::MAX)
                .saturating_sub(admitted_set.len());
            prop_assert_eq!(pop.remaining_capacity(&policy, "agent"), Some(expected_rem));
        }

        // Lowering the cap reports over_cap without evicting standing members.
        let mut tighter = PopulationPolicy::default();
        tighter.population_caps.insert("agent".to_owned(), lowered_cap);
        let over = pop.over_cap(&tighter);
        if admitted_set.len() > usize::try_from(lowered_cap).unwrap_or(usize::MAX) {
            prop_assert_eq!(over, vec![("agent".to_owned(), admitted_set.len(), lowered_cap)]);
            prop_assert_eq!(pop.remaining_capacity(&tighter, "agent"), Some(0));
        } else {
            prop_assert!(over.is_empty());
        }

        // Releasing every standing key empties the role and drops role_count to 0.
        for key in &admitted_set {
            prop_assert!(pop.release("agent", key));
            prop_assert!(!pop.release("agent", key));
        }
        prop_assert_eq!(pop.count("agent"), 0);
        prop_assert_eq!(pop.role_count(), 0);
        prop_assert_eq!(pop.total_members(), 0);
    }

    #[test]
    fn prop_event_meter_aligned_windows_exhaustion_and_prune(
        events in 0u32..6,
        window_secs in 1u64..=3_600,
        now_secs in 0u64..10_000_000,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "agent".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );
        let start = now_secs - now_secs % window_secs;
        let resets_at = start.saturating_add(window_secs);
        let mut meter = EventMeter::new();

        // Unlimited role never charges or tracks.
        prop_assert_eq!(meter.charge(&policy, "guest", now_secs), Charge::Unlimited);
        prop_assert_eq!(meter.remaining(&policy, "guest", now_secs), None);
        prop_assert_eq!(meter.tracked_roles(), 0);

        // Charge up to the exact budget within the aligned window.
        prop_assert_eq!(meter.remaining(&policy, "agent", now_secs), Some(events));
        for used_before in 0..events {
            let c = meter.charge(&policy, "agent", now_secs);
            prop_assert!(c.is_allowed());
            prop_assert!(!c.is_exhausted());
            prop_assert_eq!(
                c,
                Charge::Charged {
                    remaining: events - used_before - 1,
                }
            );
            prop_assert_eq!(
                meter.remaining(&policy, "agent", now_secs),
                Some(events - used_before - 1)
            );
        }

        // Next charge in the same window is exhausted with exact ExhaustionNotice.
        let expected_notice = ExhaustionNotice {
            role: "agent".to_owned(),
            used: events,
            limit: events,
            resets_at_secs: resets_at,
        };
        let refused = meter.charge(&policy, "agent", now_secs);
        prop_assert!(refused.is_exhausted());
        prop_assert!(!refused.is_allowed());
        prop_assert_eq!(refused, Charge::Exhausted(expected_notice.clone()));
        prop_assert_eq!(meter.exhausted(&policy, now_secs), vec![expected_notice]);
        prop_assert_eq!(meter.remaining(&policy, "agent", now_secs), Some(0));

        // Advancing to the next window resets remaining and lets prune_expired evict.
        prop_assert_eq!(meter.remaining(&policy, "agent", resets_at), Some(events));
        prop_assert!(meter.exhausted(&policy, resets_at).is_empty());
        prop_assert_eq!(meter.prune_expired(&policy, resets_at), 1);
        prop_assert_eq!(meter.tracked_roles(), 0);
    }

    #[test]
    fn prop_ws_connect_and_net_connect_contracts(
        use_wss in any::<bool>(),
        label in "[a-z][a-z0-9]{1,8}",
        port in 1u16..=65535,
        use_tcp in any::<bool>(),
        proto_count in 0usize..=MAX_WS_CONNECT_PROTOCOLS,
        max_msg in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        socket_id in any::<u64>(),
    ) {
        let scheme = if use_wss { "wss" } else { "ws" };
        let host = format!("{label}.example.com");
        let url = format!("{scheme}://{host}/stream");
        let protocols: Vec<String> = (0..proto_count).map(|i| format!("proto.{i}")).collect();

        let ws = validate_ws_connect(&json!({
            "url": url,
            "protocols": protocols,
            "max_message_bytes": max_msg,
            "idle_timeout_ms": idle_ms,
        }))
        .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

        prop_assert_eq!(&ws.host, &host);
        prop_assert_eq!(&ws.protocols, &protocols);
        prop_assert_eq!(ws.max_message_bytes, max_msg);
        prop_assert_eq!(ws.idle_timeout_ms, idle_ms);
        prop_assert_eq!(validate_ws_url(&ws.url), Some(host.clone()));
        prop_assert!(ws_entry_admits(&host, &ws.url));
        prop_assert!(!ws_entry_admits("other.example.com", &ws.url));

        // Negotiated subprotocol check.
        prop_assert_eq!(check_negotiated_protocol(&protocols, None), Ok(None));
        if let Some(first) = protocols.first() {
            prop_assert_eq!(
                check_negotiated_protocol(&protocols, Some(first.as_str())),
                Ok(Some(first.clone()))
            );
        }
        prop_assert_eq!(
            check_negotiated_protocol(&protocols, Some("unoffered.proto")),
            Err(CapError::failed_with("protocol_not_offered"))
        );

        // net.connect requires an explicit port in allowlist entries.
        let proto_name = if use_tcp { "tcp" } else { "tls" };
        let net = validate_net_connect(&json!({
            "host": host,
            "port": u32::from(port),
            "protocol": proto_name,
        }))
        .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(net.port, port);
        prop_assert_eq!(
            net.protocol,
            if use_tcp { NetProtocol::Tcp } else { NetProtocol::Tls }
        );
        prop_assert!(net_entry_admits(&net.entry, &net));
        prop_assert!(!net_entry_admits(&host, &net));

        // Close round-trip for both ws.close and net.close.
        prop_assert_eq!(validate_ws_close(&json!({ "socket": socket_id })), Ok(socket_id));
        prop_assert_eq!(validate_net_close(&json!({ "socket": socket_id })), Ok(socket_id));
    }
}

#[test]
fn population_policy_validate_and_ws_edge_cases() {
    let mut registry = RoleRegistry::new("arena");
    registry.install_starters("owner", 1_000);

    // Valid starter role policy.
    let mut valid = PopulationPolicy {
        population_caps: BTreeMap::from([("guest".to_owned(), 10)]),
        event_budgets: BTreeMap::from([(
            "guest".to_owned(),
            EventBudget {
                events: 5,
                window_secs: MAX_WINDOW_SECS,
            },
        )]),
    };
    assert_eq!(valid.validate(&registry), Ok(()));

    // Zero or over-max window rejected.
    valid.event_budgets.insert(
        "guest".to_owned(),
        EventBudget {
            events: 5,
            window_secs: 0,
        },
    );
    assert_eq!(
        valid.validate(&registry),
        Err(PolicyError::BadWindow("guest".to_owned()))
    );
    valid.event_budgets.insert(
        "guest".to_owned(),
        EventBudget {
            events: 5,
            window_secs: MAX_WINDOW_SECS + 1,
        },
    );
    assert_eq!(
        valid.validate(&registry),
        Err(PolicyError::BadWindow("guest".to_owned()))
    );

    // Unknown and overlong role names rejected.
    let mut unknown = PopulationPolicy::default();
    unknown.population_caps.insert("ghost".to_owned(), 1);
    assert_eq!(
        unknown.validate(&registry),
        Err(PolicyError::UnknownRole("ghost".to_owned()))
    );

    let mut bad_name = PopulationPolicy::default();
    bad_name
        .population_caps
        .insert("a".repeat(MAX_NAME_BYTES + 1), 1);
    assert_eq!(bad_name.validate(&registry), Err(PolicyError::BadRoleName));

    // ws.connect defaults and refusals.
    let defaulted = validate_ws_connect(&json!({ "url": "wss://relay.example.com/ws" }));
    assert!(defaulted.is_ok());
    if let Ok(ws) = defaulted {
        assert_eq!(ws.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        assert_eq!(ws.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
    }
    assert_eq!(
        validate_ws_connect(&json!({ "url": "wss://user:pass@relay.example.com/ws" })),
        Err(CapError::bad_args_with("malformed_url"))
    );
    assert_eq!(
        validate_ws_connect(&json!({ "url": "wss://relay.example.com/ws#frag" })),
        Err(CapError::bad_args_with("malformed_url"))
    );
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://relay.example.com/ws",
            "protocols": ["chat", "chat"],
        })),
        Err(CapError::bad_args_with("duplicate_protocol"))
    );
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://relay.example.com/ws",
            "max_message_bytes": 0,
        })),
        Err(CapError::bad_args_with("message_cap_out_of_range"))
    );
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://relay.example.com/ws",
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        })),
        Err(CapError::bad_args_with("idle_timeout_out_of_range"))
    );

    // ws.send and net.send checks.
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "text": "hi", "data": "aGk=" })),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1 })),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    let ok_text = validate_ws_send(&json!({ "socket": 7, "text": "hello" }));
    assert!(ok_text.is_ok());
    if let Ok(sent) = ok_text {
        assert_eq!(sent.socket, 7);
        assert_eq!(sent.payload, WsPayload::Text("hello".to_owned()));
    }
    let oversized_net = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
    assert_eq!(
        validate_net_send(&json!({ "socket": 1, "data": oversized_net })),
        Err(CapError::bad_args_with("message_too_large"))
    );
    assert_eq!(
        validate_net_connect(&json!({ "host": "example.com", "port": 0 })),
        Err(CapError::bad_args_with("port_invalid"))
    );
}
