//! Cross-module property-based tests for `agent_quota_ledger`, `query_policy`,
//! and `ws_connect` (`id-caps` audit batch `20261227-210616z`, Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, HashMap};

use id_caps::agent_quota_ledger::{
    AgentQuotaLedger, LedgerCheckedOut, LedgerExhaustion, QuotaLedgerStore, spend_by_role,
};
use id_caps::mcp_policy::Quota;
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MAX_WS_PROTOCOL_BYTES, MIN_WS_IDLE_TIMEOUT_MS, NetProtocol, WsPayload,
    check_negotiated_protocol, net_entry_admits, validate_net_close, validate_net_connect,
    validate_net_send, validate_ws_close, validate_ws_connect, validate_ws_send, validate_ws_url,
    ws_entry_admits,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;
use serde_json::json;

struct StaticAuthority {
    allow_all: bool,
    generation: u64,
}

impl GraphReadPolicy for StaticAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow_all
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn arb_quota(max_val: u64) -> impl Strategy<Value = Quota> {
    (0..=max_val, 0..=max_val, 0..=max_val).prop_map(|(frames, tool_calls, program_invocations)| {
        Quota {
            frames,
            tool_calls,
            program_invocations,
        }
    })
}

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn arb_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,8}"
}

fn arb_domain() -> impl Strategy<Value = String> {
    (arb_host_label(), arb_host_label()).prop_map(|(a, b)| format!("{a}.{b}.example"))
}

fn arb_proto_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn make_graph(tag: u8) -> LogicalGraphId {
    LogicalGraphId::new([tag; 32])
}

proptest! {
    /// Suite 1: `can_admit` matches `charge`, refused charges mutate nothing,
    /// `spend_at` is read-only, backward clocks regain nothing, and `reopen`
    /// preserves existing spend while adopting the new role/budget/cadence.
    #[test]
    fn agent_quota_ledger_charge_can_admit_and_reopen_preserves_spend(
        agent_byte in any::<u8>(),
        world in "[a-z0-9_-]{1,16}",
        role_a in "[a-z]{1,12}",
        role_b in "[a-z]{1,12}",
        budget in arb_quota(500),
        budget_b in arb_quota(500),
        charge_a in arb_quota(300),
        charge_b in arb_quota(300),
        open_ts in 1_000_u64..100_000_u64,
        back_delta in 1_u64..1_000_u64,
    ) {
        let agent = [agent_byte; 32];
        let class_a = QuotaClass {
            budget,
            replenishment: None,
        };
        let mut ledger = AgentQuotaLedger::open(agent, world.clone(), role_a.clone(), class_a, open_ts);
        prop_assert_eq!(ledger.agent_key(), &agent);
        prop_assert_eq!(ledger.world(), world.as_str());
        prop_assert_eq!(ledger.role(), role_a.as_str());
        prop_assert_eq!(ledger.budget(), budget);

        let predicted_a = ledger.can_admit(open_ts, charge_a);
        let res_a = ledger.charge(open_ts, charge_a);
        prop_assert_eq!(predicted_a, res_a.is_ok());

        let expected_spend = if res_a.is_ok() {
            charge_a
        } else {
            let err = res_a.unwrap_err();
            prop_assert_eq!(err.replenishes_at, None);
            prop_assert!(matches!(
                err.axis.as_str(),
                "frames" | "tool_calls" | "program_invocations"
            ), "matches assertion failed");
            Quota::zero()
        };
        prop_assert_eq!(ledger.spend_at(open_ts), expected_spend);
        prop_assert_eq!(ledger.spend_at(open_ts.saturating_sub(back_delta)), expected_spend);

        // Reopen with a new role and budget must preserve spend.
        let class_b = QuotaClass {
            budget: budget_b,
            replenishment: None,
        };
        ledger.reopen(role_b.clone(), class_b, open_ts + 50);
        prop_assert_eq!(ledger.role(), role_b.as_str());
        prop_assert_eq!(ledger.budget(), budget_b);
        prop_assert_eq!(ledger.spend(open_ts + 50), expected_spend);

        let before_b = ledger.spend_at(open_ts + 60);
        let predicted_b = ledger.can_admit(open_ts + 60, charge_b);
        let res_b = ledger.charge(open_ts + 60, charge_b);
        prop_assert_eq!(predicted_b, res_b.is_ok());
        if res_b.is_err() {
            prop_assert_eq!(ledger.spend_at(open_ts + 60), before_b);
        }
    }

    /// Suite 2: Replenishment ticks subtract `amount * ticks` with saturation,
    /// `LedgerExhaustion.replenishes_at` reports the next tick, and serde JSON
    /// round-trips preserve all persistent fields while rejecting unknown fields.
    #[test]
    fn agent_quota_ledger_replenishment_ticks_and_serde_roundtrip(
        agent_byte in any::<u8>(),
        frames_budget in 10_u64..200_u64,
        repl_frames in 1_u64..50_u64,
        every_secs in 1_u64..600_u64,
        open_ts in 1_000_u64..50_000_u64,
        ticks_elapsed in 0_u64..10_u64,
        extra_secs in 0_u64..599_u64,
    ) {
        let extra = extra_secs % every_secs;
        let agent = [agent_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: frames_budget,
                tool_calls: 100,
                program_invocations: 100,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: repl_frames,
                    tool_calls: 0,
                    program_invocations: 0,
                },
            }),
        };
        let mut ledger = AgentQuotaLedger::open(agent, "w-repl", "worker", class, open_ts);
        let full_charge = Quota {
            frames: frames_budget,
            tool_calls: 0,
            program_invocations: 0,
        };
        prop_assert!(ledger.charge(open_ts, full_charge).is_ok());

        // Over-budget charge at open_ts fails with replenishes_at == Some(open_ts + every_secs).
        let over = Quota {
            frames: 1,
            tool_calls: 0,
            program_invocations: 0,
        };
        let err: LedgerExhaustion = ledger.charge(open_ts, over).unwrap_err();
        prop_assert_eq!(err.axis.as_str(), "frames");
        prop_assert_eq!(err.replenishes_at, Some(open_ts.saturating_add(every_secs)));

        let later = open_ts
            .saturating_add(ticks_elapsed.saturating_mul(every_secs))
            .saturating_add(extra);
        let expected_frames = frames_budget.saturating_sub(repl_frames.saturating_mul(ticks_elapsed));
        prop_assert_eq!(ledger.spend_at(later).frames, expected_frames);
        prop_assert_eq!(ledger.spend(later).frames, expected_frames);

        // JSON round-trip preserves ledger state and rejects unknown fields.
        let encoded = serde_json::to_string(&ledger).unwrap();
        let decoded: AgentQuotaLedger = serde_json::from_str(&encoded).unwrap();
        let mut raw_val = serde_json::to_value(&decoded).unwrap();
        prop_assert_eq!(decoded, ledger);
        raw_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected_field".to_owned(), json!(true));
        prop_assert!(serde_json::from_value::<AgentQuotaLedger>(raw_val).is_err());
    }

    /// Suite 3: `QuotaLedgerStore` enforces exclusive checkout, generation
    /// fencing after `release` + re-open, snapshot/restore convergence, and
    /// consistent `spend_by_role` aggregation.
    #[test]
    fn quota_ledger_store_exclusive_checkout_generation_fencing_and_restore(
        agent_a in any::<u8>(),
        agent_b in any::<u8>(),
        world in "[a-z0-9_-]{1,12}",
        spend_first in 1_u64..40_u64,
        spend_dropped in 1_u64..40_u64,
        spend_second in 1_u64..40_u64,
        now in 1_000_u64..10_000_u64,
    ) {
        let key_a = [agent_a; 32];
        let key_b = [agent_b.wrapping_add(1); 32];
        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: 200,
                program_invocations: 50,
            },
            replenishment: None,
        };

        let mut store = QuotaLedgerStore::new();
        prop_assert!(!store.is_checked_out(&key_a, &world));
        prop_assert!(store.release(&key_a, &world).is_none());

        // Session 1: open, charge, close (banks spend_first).
        let mut h1 = store.open(key_a, world.clone(), "role-a", class, now).unwrap();
        prop_assert!(store.is_checked_out(&key_a, &world));
        let dup_err: LedgerCheckedOut = store
            .open(key_a, world.clone(), "role-a", class, now)
            .unwrap_err();
        prop_assert_eq!(dup_err.agent_key, key_a);
        prop_assert_eq!(dup_err.world.as_str(), world.as_str());

        let c1 = Quota {
            frames: 0,
            tool_calls: spend_first,
            program_invocations: 0,
        };
        prop_assert!(h1.charge(now, c1).is_ok());
        prop_assert!(store.close(h1));
        prop_assert!(!store.is_checked_out(&key_a, &world));
        prop_assert_eq!(store.spend_for_agent(&key_a, &world, now), Some(c1));

        // Session 2: open, charge unbanked spend_dropped, then force release.
        let mut h_stale = store.open(key_a, world.clone(), "role-a", class, now + 10).unwrap();
        let c_drop = Quota {
            frames: 0,
            tool_calls: spend_dropped,
            program_invocations: 0,
        };
        prop_assert!(h_stale.charge(now + 10, c_drop).is_ok());
        let recovered = store.release(&key_a, &world).unwrap();
        prop_assert!(!store.is_checked_out(&key_a, &world));
        prop_assert_eq!(recovered.spend_at(now + 10), c1);

        // Session 3: re-open issues a newer generation; stale handle close is ignored.
        let mut h_new = store.open(key_a, world.clone(), "role-a", class, now + 20).unwrap();
        let c2 = Quota {
            frames: 0,
            tool_calls: spend_second,
            program_invocations: 0,
        };
        prop_assert!(h_new.charge(now + 20, c2).is_ok());
        prop_assert!(!store.close(h_stale));
        prop_assert!(store.is_checked_out(&key_a, &world));
        prop_assert!(store.close(h_new));

        let expected_a = Quota {
            frames: 0,
            tool_calls: spend_first + spend_second,
            program_invocations: 0,
        };
        prop_assert_eq!(store.spend_for_agent(&key_a, &world, now + 20), Some(expected_a));

        // Add second agent in a distinct world or key and verify restore + spend_by_role.
        if key_b != key_a {
            let mut hb = store.open(key_b, world.clone(), "role-b", class, now + 30).unwrap();
            prop_assert!(hb.charge(now + 30, c1).is_ok());
            prop_assert!(store.close(hb));
        }

        let snap = store.ledgers();
        let snap_json = serde_json::to_string(&snap).unwrap();
        let restored_vec: Vec<AgentQuotaLedger> = serde_json::from_str(&snap_json).unwrap();
        let restored = QuotaLedgerStore::restore(restored_vec.clone());
        prop_assert!(!restored.is_checked_out(&key_a, &world));
        prop_assert_eq!(
            restored.spend_for_agent(&key_a, &world, now + 30),
            Some(expected_a)
        );

        let mut mutable_snap = restored_vec;
        let by_role_free: BTreeMap<String, Quota> = spend_by_role(&mut mutable_snap, now + 30);
        prop_assert_eq!(restored.spend_by_role(now + 30), by_role_free);
    }

    /// Suite 4: `QuerySensitivity` ordering, predicates, `QueryOrigin` rules,
    /// and `ClassifiedQueryContext` S2 default for unlabeled graphs.
    #[test]
    fn query_policy_sensitivity_origin_truth_table_and_unlabeled_s2_default(
        labeled_tag in 1_u8..120_u8,
        unlabeled_tag in 121_u8..250_u8,
        labeled_sens in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        prop_assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S0 < QuerySensitivity::S1);
        prop_assert!(QuerySensitivity::S1 < QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S2 < QuerySensitivity::S3);

        prop_assert_eq!(labeled_sens.is_public(), labeled_sens == QuerySensitivity::S0);
        prop_assert_eq!(labeled_sens.is_restricted(), labeled_sens == QuerySensitivity::S3);
        prop_assert_eq!(origin.is_local(), origin == QueryOrigin::Local);
        prop_assert_eq!(origin.is_remote(), origin == QueryOrigin::Remote);

        let expected_origin_allow =
            !(origin == QueryOrigin::Remote && labeled_sens == QuerySensitivity::S3);
        prop_assert_eq!(labeled_sens.allows_origin(origin), expected_origin_allow);

        let g_labeled = make_graph(labeled_tag);
        let g_unlabeled = make_graph(unlabeled_tag);
        let mut catalogue = HashMap::new();
        catalogue.insert(g_labeled, labeled_sens);

        let ctx = ClassifiedQueryContext::new(&catalogue, clearance, origin);
        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);
        prop_assert_eq!(ctx.effective_sensitivity(&g_labeled), labeled_sens);
        prop_assert_eq!(ctx.effective_sensitivity(&g_unlabeled), QuerySensitivity::S2);

        prop_assert_eq!(
            ctx.permits_classification(&g_labeled),
            labeled_sens <= clearance && expected_origin_allow
        );
        prop_assert_eq!(
            ctx.permits_classification(&g_unlabeled),
            QuerySensitivity::S2 <= clearance
        );
    }

    /// Suite 5: `ClassifiedGraphPolicy` is strictly deny-wins over underlying
    /// `GraphReadPolicy` and always enforces `DisclosureProfile::LowDisclosure`.
    #[test]
    fn query_policy_classified_graph_policy_deny_wins_and_low_disclosure(
        allow_all in any::<bool>(),
        base_gen in any::<u64>(),
        graph_tag in any::<u8>(),
        graph_sens in proptest::option::of(arb_sensitivity()),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let authority = StaticAuthority {
            allow_all,
            generation: base_gen,
        };
        let graph = make_graph(graph_tag);
        let mut classifications = HashMap::new();
        if let Some(level) = graph_sens {
            classifications.insert(graph, level);
        }
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance,
            origin,
        };

        prop_assert_eq!(policy.disclosure_profile(), DisclosureProfile::LowDisclosure);

        let effective = graph_sens.unwrap_or(QuerySensitivity::S2);
        let expected = allow_all && effective <= clearance && effective.allows_origin(origin);
        prop_assert_eq!(policy.may_read(&graph), expected);
        if !allow_all {
            prop_assert!(!policy.may_read(&graph));
        }
        if origin == QueryOrigin::Remote && effective == QuerySensitivity::S3 {
            prop_assert!(!policy.may_read(&graph));
        }
    }

    /// Suite 6: `ClassifiedGraphPolicy::authority_generation` is invariant to
    /// `HashMap` insertion order and sensitive to clearance, origin, authority
    /// generation, and reclassification changes.
    #[test]
    fn query_policy_authority_generation_order_independence_and_reclassification(
        base_gen in any::<u64>(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        s1 in arb_sensitivity(),
        s2 in arb_sensitivity(),
        s3 in arb_sensitivity(),
    ) {
        let g1 = make_graph(1);
        let g2 = make_graph(2);
        let g3 = make_graph(3);

        let mut map_fwd = HashMap::new();
        map_fwd.insert(g1, s1);
        map_fwd.insert(g2, s2);
        map_fwd.insert(g3, s3);

        let mut map_rev = HashMap::new();
        map_rev.insert(g3, s3);
        map_rev.insert(g2, s2);
        map_rev.insert(g1, s1);

        let auth = StaticAuthority {
            allow_all: true,
            generation: base_gen,
        };
        let p_fwd = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_fwd,
            clearance,
            origin,
        };
        let p_rev = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_rev,
            clearance,
            origin,
        };
        let gen_fwd = p_fwd.authority_generation();
        prop_assert_eq!(gen_fwd, p_rev.authority_generation());

        // Changing origin must change the generation digest.
        let alt_origin = match origin {
            QueryOrigin::Local => QueryOrigin::Remote,
            QueryOrigin::Remote => QueryOrigin::Local,
        };
        let p_origin = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_fwd,
            clearance,
            origin: alt_origin,
        };
        prop_assert_ne!(gen_fwd, p_origin.authority_generation());

        // Reclassifying g1 to a different sensitivity must change the generation digest.
        let alt_s1 = match s1 {
            QuerySensitivity::S0 => QuerySensitivity::S1,
            QuerySensitivity::S1 => QuerySensitivity::S2,
            QuerySensitivity::S2 => QuerySensitivity::S3,
            QuerySensitivity::S3 => QuerySensitivity::S0,
        };
        let mut map_reclass = map_fwd.clone();
        map_reclass.insert(g1, alt_s1);
        let p_reclass = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_reclass,
            clearance,
            origin,
        };
        prop_assert_ne!(gen_fwd, p_reclass.authority_generation());

        // Advancing underlying authority generation must change the digest.
        let auth_next = StaticAuthority {
            allow_all: true,
            generation: base_gen.wrapping_add(1),
        };
        let p_next = ClassifiedGraphPolicy {
            authority: &auth_next,
            classifications: &map_fwd,
            clearance,
            origin,
        };
        prop_assert_ne!(gen_fwd, p_next.authority_generation());
    }

    /// Suite 7: `ws.connect` URL validation, defaults, protocol limits/tokens,
    /// allowlist `ws_entry_admits`, and `check_negotiated_protocol`.
    #[test]
    fn ws_connect_url_defaults_protocols_and_allowlist_invariants(
        use_wss in any::<bool>(),
        domain in arb_domain(),
        path in "[a-z0-9/_-]{0,16}",
        proto_a in arb_proto_token(),
        proto_b in arb_proto_token(),
        msg_bytes in 1_u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
    ) {
        let scheme = if use_wss { "wss" } else { "ws" };
        let url = format!("{scheme}://{domain}/{path}");
        let host = validate_ws_url(&url).unwrap();
        prop_assert_eq!(host.as_str(), domain.as_str());

        // Reject http/https schemes, credentials, and fragments.
        let https_url = format!("https://{domain}/{path}");
        prop_assert!(validate_ws_url(&https_url).is_none());
        let cred_url = format!("{scheme}://user:pass@{domain}/{path}");
        prop_assert!(validate_ws_url(&cred_url).is_none());
        let frag_url = format!("{scheme}://{domain}/{path}#frag");
        prop_assert!(validate_ws_url(&frag_url).is_none());

        // Bare connect applies defaults.
        let bare = validate_ws_connect(&json!({ "url": url })).unwrap();
        prop_assert_eq!(bare.host.as_str(), domain.as_str());
        prop_assert_eq!(bare.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        prop_assert_eq!(bare.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
        prop_assert!(bare.protocols.is_empty());

        // Explicit valid bounds and unique protocols succeed.
        let protocols = if proto_a == proto_b {
            vec![proto_a.clone()]
        } else {
            vec![proto_a.clone(), proto_b.clone()]
        };
        let full = validate_ws_connect(&json!({
            "url": url,
            "protocols": protocols,
            "max_message_bytes": msg_bytes,
            "idle_timeout_ms": idle_ms,
        }))
        .unwrap();
        prop_assert_eq!(full.max_message_bytes, msg_bytes);
        prop_assert_eq!(full.idle_timeout_ms, idle_ms);

        // Duplicate protocol is rejected.
        let dup_err = validate_ws_connect(&json!({
            "url": url,
            "protocols": [proto_a.clone(), proto_a.clone()],
        }))
        .unwrap_err();
        prop_assert_eq!(dup_err.reason().map(String::as_str), Some("duplicate_protocol"));

        // Over-limit protocol count is rejected.
        let too_many: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
            .map(|i| format!("p{i}"))
            .collect();
        let many_err = validate_ws_connect(&json!({
            "url": url,
            "protocols": too_many,
        }))
        .unwrap_err();
        prop_assert_eq!(many_err.reason().map(String::as_str), Some("too_many_protocols"));

        // Over-long protocol token is rejected.
        let long_proto = "a".repeat(MAX_WS_PROTOCOL_BYTES + 1);
        let long_err = validate_ws_connect(&json!({
            "url": url,
            "protocols": [long_proto],
        }))
        .unwrap_err();
        prop_assert_eq!(long_err.reason().map(String::as_str), Some("protocol_invalid"));

        // Out-of-range message cap and idle timeout are rejected.
        let zero_msg = validate_ws_connect(&json!({ "url": url, "max_message_bytes": 0 })).unwrap_err();
        prop_assert_eq!(zero_msg.reason().map(String::as_str), Some("message_cap_out_of_range"));
        let low_idle = validate_ws_connect(&json!({
            "url": url,
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        }))
        .unwrap_err();
        prop_assert_eq!(low_idle.reason().map(String::as_str), Some("idle_timeout_out_of_range"));

        // Allowlist matches bare host on default port and rejects unrelated explicit port.
        prop_assert!(ws_entry_admits(&domain, &url));
        let port_entry = format!("{domain}:8443");
        prop_assert!(!ws_entry_admits(&port_entry, &url));

        // Negotiated subprotocol must be None or exact member of offered list.
        prop_assert_eq!(check_negotiated_protocol(&full.protocols, None).unwrap(), None);
        prop_assert_eq!(
            check_negotiated_protocol(&full.protocols, Some(&proto_a)).unwrap(),
            Some(proto_a.clone())
        );
        let unoffered = format!("{proto_a}-other");
        if !full.protocols.contains(&unoffered) {
            let neg_err = check_negotiated_protocol(&full.protocols, Some(&unoffered)).unwrap_err();
            prop_assert_eq!(neg_err.reason().map(String::as_str), Some("protocol_not_offered"));
        }
    }

    /// Suite 8: `net.connect`, `net.send`, `ws.send`, `ws.close`, and `net.close`
    /// contract validation, port/protocol bounds, explicit-port allowlist, and
    /// payload exclusivity.
    #[test]
    fn net_connect_and_send_close_validation_invariants(
        domain in arb_domain(),
        port in 1_u16..=u16::MAX,
        use_tcp in any::<bool>(),
        socket in any::<u64>(),
        text_len in 0_usize..256_usize,
        b64_groups in 0_usize..128_usize,
    ) {
        let proto_val = if use_tcp { Some("tcp") } else { Some("tls") };
        let conn = validate_net_connect(&json!({
            "host": domain,
            "port": u32::from(port),
            "protocol": proto_val,
        }))
        .unwrap();
        prop_assert_eq!(conn.host.as_str(), domain.as_str());
        prop_assert_eq!(conn.port, port);
        prop_assert_eq!(
            conn.protocol,
            if use_tcp { NetProtocol::Tcp } else { NetProtocol::Tls }
        );
        prop_assert_eq!(conn.entry.clone(), format!("{domain}:{port}"));

        // Omitting protocol defaults to TLS.
        let default_conn = validate_net_connect(&json!({
            "host": domain,
            "port": u32::from(port),
        }))
        .unwrap();
        prop_assert_eq!(default_conn.protocol, NetProtocol::Tls);

        // Allowlist requires explicit host:port; bare web host never admits net.connect.
        let host_port = format!("{domain}:{port}");
        prop_assert!(net_entry_admits(&host_port, &conn));
        prop_assert!(!net_entry_admits(&domain, &conn));

        // Port 0 and > 65535 are rejected with port_invalid; unknown protocol fails.
        let p0 = validate_net_connect(&json!({ "host": domain, "port": 0 })).unwrap_err();
        prop_assert_eq!(p0.reason().map(String::as_str), Some("port_invalid"));
        let p_hi = validate_net_connect(&json!({ "host": domain, "port": 65_536 })).unwrap_err();
        prop_assert_eq!(p_hi.reason().map(String::as_str), Some("port_invalid"));
        let bad_proto = validate_net_connect(&json!({
            "host": domain,
            "port": u32::from(port),
            "protocol": "udp",
        }))
        .unwrap_err();
        prop_assert_eq!(bad_proto.reason().map(String::as_str), Some("protocol_not_allowed"));

        // net.send accepts bounded base64 and rejects payloads exceeding MAX_NET_SEND_BYTES.
        let b64 = "AAAA".repeat(b64_groups);
        let (ns_sock, ns_data) =
            validate_net_send(&json!({ "socket": socket, "data": b64 })).unwrap();
        prop_assert_eq!(ns_sock, socket);
        prop_assert_eq!(ns_data.clone(), b64);

        let too_big_net = "A".repeat((MAX_NET_SEND_BYTES / 3 + 1) * 4);
        let net_big_err =
            validate_net_send(&json!({ "socket": socket, "data": too_big_net })).unwrap_err();
        prop_assert_eq!(net_big_err.reason().map(String::as_str), Some("message_too_large"));

        // ws.send enforces XOR of text and data.
        let txt = "x".repeat(text_len);
        let ws_txt = validate_ws_send(&json!({ "socket": socket, "text": txt })).unwrap();
        prop_assert_eq!(ws_txt.socket, socket);
        prop_assert_eq!(ws_txt.payload, WsPayload::Text(txt.clone()));

        let ws_bin = validate_ws_send(&json!({ "socket": socket, "data": ns_data })).unwrap();
        prop_assert_eq!(ws_bin.payload, WsPayload::Base64(ns_data));

        let both_err = validate_ws_send(&json!({
            "socket": socket,
            "text": txt,
            "data": "YQ==",
        }))
        .unwrap_err();
        prop_assert_eq!(both_err.reason().map(String::as_str), Some("one_of_text_or_data"));
        let neither_err = validate_ws_send(&json!({ "socket": socket })).unwrap_err();
        prop_assert_eq!(neither_err.reason().map(String::as_str), Some("one_of_text_or_data"));

        // Close validators round-trip socket and reject unknown fields.
        prop_assert_eq!(validate_ws_close(&json!({ "socket": socket })).unwrap(), socket);
        prop_assert_eq!(validate_net_close(&json!({ "socket": socket })).unwrap(), socket);
        let extra_close = validate_net_close(&json!({ "socket": socket, "extra": 1 })).unwrap_err();
        prop_assert_eq!(extra_close.reason().map(String::as_str), Some("malformed_args"));
    }

    /// Suite 9: Cross-module composition — an outbound socket capability call
    /// guarded by `ClassifiedGraphPolicy`, `ws_entry_admits`, and `QuotaLedgerStore`
    /// only charges quota when all upstream gates admit, and banks exact spend
    /// across leave/rejoin cycles.
    #[test]
    fn xmod_classified_quota_gated_ws_capability_composition(
        agent_byte in any::<u8>(),
        graph_tag in any::<u8>(),
        graph_sens in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        domain in arb_domain(),
        allow_host in any::<bool>(),
        budget_calls in 0_u64..5_u64,
        attempts in 1_u64..6_u64,
        now in 1_000_u64..10_000_u64,
    ) {
        let agent = [agent_byte; 32];
        let graph = make_graph(graph_tag);
        let mut catalogue = HashMap::new();
        catalogue.insert(graph, graph_sens);

        let authority = StaticAuthority {
            allow_all: true,
            generation: 7,
        };
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &catalogue,
            clearance,
            origin,
        };

        let url = format!("wss://{domain}/stream");
        let conn = validate_ws_connect(&json!({ "url": url })).unwrap();
        let allowlist_entry = if allow_host {
            domain.clone()
        } else {
            format!("other.{domain}")
        };
        let host_admitted = ws_entry_admits(&allowlist_entry, &conn.url);
        prop_assert_eq!(host_admitted, allow_host);

        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: budget_calls,
                program_invocations: 0,
            },
            replenishment: None,
        };
        let mut store = QuotaLedgerStore::new();
        let mut ledger = store.open(agent, "world-xmod", "bridge", class, now).unwrap();

        let mut admitted_count = 0_u64;
        let single_call = Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        };
        for step in 0..attempts {
            if policy.may_read(&graph)
                && ws_entry_admits(&allowlist_entry, &conn.url)
                && ledger.charge(now + step, single_call).is_ok()
            {
                admitted_count += 1;
            }
        }

        let upstream_ok = policy.may_read(&graph) && allow_host;
        let expected_admitted = if upstream_ok {
            attempts.min(budget_calls)
        } else {
            0
        };
        prop_assert_eq!(admitted_count, expected_admitted);
        prop_assert_eq!(ledger.spend_at(now + attempts).tool_calls, expected_admitted);

        // Close and verify banked spend survives reopen.
        prop_assert!(store.close(ledger));
        let reopened = store
            .open(agent, "world-xmod", "bridge", class, now + attempts + 1)
            .unwrap();
        prop_assert_eq!(reopened.spend_at(now + attempts + 1).tool_calls, expected_admitted);
        prop_assert!(store.close(reopened));
    }
}
