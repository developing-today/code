#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for [`id_caps::world_facts`],
//! [`id_caps::revocation_freshness`], and [`id_caps::mcp_gateway`].
//!
//! Run 84 (`190130z`) additive producer batch (`Refs #20785`, `Refs #4403`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use id_caps::platform_declaration::{PlatformDeclaration, roc_world_platform_declaration};
use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_caps::world_caps::CATALOG;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;
use serde_json::{Value, json};

#[derive(Debug, Clone)]
struct MapResolver {
    entries: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.entries
            .get(target)
            .cloned()
            .unwrap_or(McpResolution::NotMcp)
    }
}

#[derive(Debug, Clone)]
struct SharedEndpointClient {
    tools: Arc<Mutex<BTreeMap<String, Vec<Value>>>>,
    calls: Arc<Mutex<Vec<(String, String, Value)>>>,
}

impl SharedEndpointClient {
    fn new() -> Self {
        Self {
            tools: Arc::new(Mutex::new(BTreeMap::new())),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn set_tools(&self, endpoint: &str, list: Vec<Value>) {
        if let Ok(mut guard) = self.tools.lock() {
            guard.insert(endpoint.to_owned(), list);
        }
    }

    fn take_calls(&self) -> Vec<(String, String, Value)> {
        self.calls
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default()
    }
}

impl McpEndpointClient for SharedEndpointClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        let guard = self
            .tools
            .lock()
            .map_err(|_| "client tools lock poisoned".to_owned())?;
        Ok(guard.get(endpoint).cloned().unwrap_or_default())
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        if let Ok(mut guard) = self.calls.lock() {
            guard.push((endpoint.to_owned(), tool.to_owned(), arguments.clone()));
        }
        Ok(json!({
            "content": [{ "type": "text", "text": format!("{endpoint}:{tool}") }],
            "isError": false,
        }))
    }
}

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn sample_platform(seed: [u8; 32]) -> PlatformDeclaration {
    let key = SigningKey::from_bytes(&seed);
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        1_700_000_000,
    )
}

fn build_valid_facts(
    platform: &PlatformDeclaration,
    operator_seed: [u8; 32],
    world: String,
    ruleset: String,
    epoch: u64,
    policy: PersistencePolicy,
    issued_at: u64,
    expires_delta: Option<u64>,
    cap_mask: u8,
) -> (SigningKey, WorldFacts) {
    let key = SigningKey::from_bytes(&operator_seed);
    let mut caps = Vec::new();
    for (idx, cap) in platform.offered_capabilities.iter().take(6).enumerate() {
        if ((cap_mask >> idx) & 1) == 1 {
            caps.push(cap.clone());
        }
    }
    if caps.is_empty()
        && let Some(first) = platform.offered_capabilities.first()
    {
        caps.push(first.clone());
    }
    let expires_at = expires_delta.map(|d| issued_at.saturating_add(d.max(1)));
    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world,
        operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        ruleset,
        exercised_capabilities: caps,
        persistence_policy: policy,
        platform_digest: platform.digest(),
        issued_at,
        expires_at,
    };
    (key, facts)
}

proptest! {
    #[test]
    fn prop_world_facts_canonical_and_signed_wire_roundtrip(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        world in arb_ident(),
        ruleset in arb_ident(),
        epoch in 1_u64..10_000,
        policy in arb_policy(),
        issued_at in 1_u64..1_000_000_000,
        expires_delta in prop::option::of(1_u64..100_000),
        cap_mask in any::<u8>(),
        flip_byte in 0_usize..64,
        flip_bit in 0_u8..8,
        trailing in any::<u8>(),
    ) {
        let platform = sample_platform(plat_seed);
        let (key, facts) = build_valid_facts(
            &platform,
            op_seed,
            world,
            ruleset,
            epoch,
            policy,
            issued_at,
            expires_delta,
            cap_mask,
        );

        let canonical = facts.canonical_bytes();
        let decoded_facts = WorldFacts::from_canonical_bytes(&canonical);
        prop_assert_eq!(decoded_facts, Ok(facts.clone()));

        let mut extended_canonical = canonical;
        extended_canonical.push(trailing);
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&extended_canonical),
            Err(WorldFactsRefusal::MalformedEncoding)
        );

        let signed = SignedWorldFacts::sign(facts, &key);
        let wire = signed.to_bytes();
        let decoded_signed = SignedWorldFacts::from_bytes(&wire);
        prop_assert_eq!(decoded_signed.as_ref(), Ok(&signed));

        if let Ok(roundtripped) = decoded_signed {
            prop_assert_eq!(roundtripped.facts.digest(), signed.facts.digest());
            prop_assert_eq!(roundtripped.facts.digest_bytes(), signed.facts.digest_bytes());
            prop_assert_eq!(
                roundtripped.verify_and_validate(&platform, Some(epoch - 1)),
                Ok(())
            );
        }

        let mut tampered = signed;
        tampered.signature[flip_byte] ^= 1_u8 << flip_bit;
        prop_assert_eq!(
            tampered.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );
    }

    #[test]
    fn prop_world_facts_exercised_subset_and_epoch_monotonicity(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        world in arb_ident(),
        ruleset in arb_ident(),
        prev_epoch in 1_u64..50_000,
        non_forward_delta in 0_u64..50_000,
        issued_at in 10_u64..1_000_000,
        bad_expiry_delta in 0_u64..10,
    ) {
        let mut platform = sample_platform(plat_seed);
        prop_assume!(platform.offered_capabilities.len() >= 2);
        let dropped = platform.offered_capabilities.pop().unwrap_or_default();
        let (key, mut facts) = build_valid_facts(
            &platform,
            op_seed,
            world,
            ruleset,
            prev_epoch.saturating_sub(non_forward_delta),
            PersistencePolicy::LocalDurable,
            issued_at,
            None,
            1,
        );

        let offered_epoch = facts.epoch;
        let epoch_res = validate_world_facts(&facts, &platform, Some(prev_epoch));
        prop_assert_eq!(
            epoch_res.clone(),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: prev_epoch,
                offered: offered_epoch,
            })
        );
        if let Err(refusal) = epoch_res {
            prop_assert_eq!(refusal.code(), "epoch_not_forward");
        }

        facts.epoch = prev_epoch.saturating_add(1);
        facts.expires_at = Some(issued_at.saturating_sub(bad_expiry_delta));
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(prev_epoch)),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );

        facts.expires_at = None;
        if CATALOG.contains(&dropped.as_str()) {
            facts.exercised_capabilities = vec![dropped.clone()];
            prop_assert_eq!(
                validate_world_facts(&facts, &platform, Some(prev_epoch)),
                Err(WorldFactsRefusal::CapabilityNotOffered(dropped))
            );
        }

        facts.exercised_capabilities = vec![platform.offered_capabilities[0].clone()];
        let mut wrong_digest = facts.platform_digest.clone();
        let replacement = if wrong_digest.starts_with('a') { "b" } else { "a" };
        wrong_digest.replace_range(0..1, replacement);
        facts.platform_digest = wrong_digest;
        let signed_wrong = SignedWorldFacts::sign(facts, &key);
        prop_assert_eq!(
            signed_wrong.verify_and_validate(&platform, Some(prev_epoch)),
            Err(WorldFactsRefusal::PlatformDigestMismatch)
        );
    }

    #[test]
    fn prop_world_facts_persistence_policy_wire_bijection(
        policy in arb_policy(),
        arbitrary in "[a-z0-9_-]{0,24}",
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        let is_known = matches!(
            arbitrary.as_str(),
            "ephemeral" | "local-durable" | "replicated-durable"
        );
        prop_assert_eq!(PersistencePolicy::from_name(&arbitrary).is_some(), is_known);
    }

    #[test]
    fn prop_revocation_freshness_stricter_of_lattice_laws(
        age_a in prop::option::of(0_u64..10_000),
        age_b in prop::option::of(0_u64..10_000),
        cp_a in 0_u64..10_000,
        cp_b in 0_u64..10_000,
        pos_cp in 0_u64..10_000,
        confirmed_at in prop::option::of(0_u64..20_000),
        now in 0_u64..20_000,
        ns in arb_ident(),
    ) {
        let id = InputId::new("revocations");
        let fa = Frontier::from_inputs([(id.clone(), InputFrontier::relation(cp_a))]);
        let fb = Frontier::from_inputs([(id.clone(), InputFrontier::relation(cp_b))]);

        let mut ca = FreshnessContract::at_least(fa);
        if let Some(a) = age_a {
            ca = ca.with_max_age(a);
        }
        let mut cb = FreshnessContract::at_least(fb);
        if let Some(b) = age_b {
            cb = cb.with_max_age(b);
        }

        let ab = ca.stricter_of(&cb);
        let ba = cb.stricter_of(&ca);
        prop_assert_eq!(ab.clone(), ba);
        prop_assert_eq!(ca.stricter_of(&ca), Ok(ca.clone()));
        prop_assert_eq!(
            ca.stricter_of(&FreshnessContract::serve_and_name()),
            Ok(ca.clone())
        );

        prop_assert!(ab.is_ok());
        if let Ok(joined) = ab {
            let pos_frontier = Frontier::from_inputs([(id, InputFrontier::relation(pos_cp))]);
            let pos = match confirmed_at {
                Some(at) => PolicyPosition::confirmed(pos_frontier, at),
                None => PolicyPosition::unconfirmed(pos_frontier),
            };

            if decide(&ns, &joined, &pos, now).is_served() {
                prop_assert!(decide(&ns, &ca, &pos, now).is_served());
                prop_assert!(decide(&ns, &cb, &pos, now).is_served());
            }
        }
    }

    #[test]
    fn prop_revocation_freshness_diverged_and_conflict_fail_closed(
        h1 in 0_u64..10_000,
        dh in 1_u64..10_000,
        t2 in 0_u64..10_000,
        dt in 1_u64..10_000,
        now in 1_u64..100_000,
        ns in arb_ident(),
    ) {
        let id = InputId::new("roles");
        let h2 = h1.saturating_add(dh);
        let t1 = t2.saturating_add(dt);
        let f1 = Frontier::from_inputs([(id.clone(), InputFrontier::list(h1, t1))]);
        let f2 = Frontier::from_inputs([(id.clone(), InputFrontier::list(h2, t2))]);

        let c1 = FreshnessContract::at_least(f1);
        let c2 = FreshnessContract::at_least(f2.clone());
        prop_assert_eq!(
            c1.stricter_of(&c2),
            Err(ContractConflict { input: id.clone() })
        );

        let decision = decide(&ns, &c1, &PolicyPosition::confirmed(f2, now), now);
        prop_assert!(decision.is_refused());
        if let Some(refusal) = decision.refusal() {
            prop_assert_eq!(refusal, &FreshnessRefusal::Diverged { inputs: vec![id] });
            prop_assert!(refusal.is_frontier_mismatch());
            prop_assert!(!refusal.is_temporal());
            prop_assert_eq!(refusal.code(), "policy_view_diverged");
        }
    }

    #[test]
    fn prop_revocation_freshness_precedence_and_clock_skew(
        req_cp in 1_u64..10_000,
        lag_delta in 1_u64..10_000,
        max_age in 0_u64..5_000,
        now in 10_000_u64..20_000,
        skew in 1_u64..5_000,
        ns in arb_ident(),
    ) {
        let id = InputId::new("revocations");
        let req = Frontier::from_inputs([(id.clone(), InputFrontier::relation(req_cp))]);
        let contract = FreshnessContract::at_least(req.clone()).with_max_age(max_age);

        // Behind frontier takes precedence over ConfirmedInFuture / NeverConfirmed.
        let behind_cp = req_cp.saturating_sub(lag_delta).min(req_cp - 1);
        let behind_frontier = Frontier::from_inputs([(id.clone(), InputFrontier::relation(behind_cp))]);
        let future_pos = PolicyPosition::confirmed(behind_frontier, now.saturating_add(skew));
        let dec_precedence = decide(&ns, &contract, &future_pos, now);
        prop_assert_eq!(
            dec_precedence,
            FreshnessDecision::Refuse(FreshnessRefusal::Behind {
                missing: Vec::new(),
                lagging: vec![id],
            })
        );

        // Satisfied frontier + future confirmation -> ConfirmedInFuture.
        let ok_future = PolicyPosition::confirmed(req.clone(), now.saturating_add(skew));
        prop_assert_eq!(
            decide(&ns, &contract, &ok_future, now),
            FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                confirmed_at: now.saturating_add(skew),
                now,
            })
        );

        // Satisfied frontier + unconfirmed -> NeverConfirmed.
        let ok_unconfirmed = PolicyPosition::unconfirmed(req.clone());
        prop_assert_eq!(
            decide(&ns, &contract, &ok_unconfirmed, now),
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );

        // Satisfied frontier + within max_age -> Serve with exact age_secs.
        let age = max_age.min(now);
        let fresh_pos = PolicyPosition::confirmed(req, now - age);
        let served = decide(&ns, &contract, &fresh_pos, now);
        prop_assert!(served.is_served());
        if let Some(read_pos) = served.position() {
            prop_assert_eq!(read_pos.age_secs, Some(age));
            prop_assert_eq!(read_pos.contract, "max-age+at-least");
        }

        // serve_and_name never refuses even on future confirmation or empty frontier.
        prop_assert!(
            decide(&ns, &FreshnessContract::serve_and_name(), &ok_future, now).is_served()
        );
    }

    #[test]
    fn prop_mcp_gateway_alias_for_charset_length_and_fallback(target in ".*") {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
        prop_assert_eq!(alias_for(&alias), alias);
    }

    #[test]
    fn prop_mcp_gateway_reserved_admin_names_never_shadowed(
        safe_tool in "[a-z][a-z0-9_]{1,12}",
    ) {
        prop_assume!(safe_tool != "mcp_attach" && safe_tool != "mcp_detach" && safe_tool != "mcp_status");

        let client = SharedEndpointClient::new();
        client.set_tools(
            "ep://id",
            vec![
                json!({ "name": "mcp_attach" }),
                json!({ "name": "mcp_detach" }),
                json!({ "name": "mcp_status" }),
                json!({ "name": safe_tool.clone() }),
            ],
        );

        let mut entries = BTreeMap::new();
        entries.insert(
            "ns/id".to_owned(),
            McpResolution::Mcp {
                endpoint: "ep://id".to_owned(),
            },
        );
        let resolver = MapResolver { entries };
        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let _ = registry.attach(&["ns/id"], AttachOrigin::AdminRuntime, &resolver);

        let gateway = McpGateway::new(
            registry,
            Box::new(resolver),
            Box::new(client),
            true,
        );

        prop_assert!(gateway.route(ATTACH_TOOL).is_none());
        prop_assert!(gateway.route(DETACH_TOOL).is_none());
        prop_assert!(gateway.route(STATUS_TOOL).is_none());
        let expected_merged = format!("id_{safe_tool}");
        prop_assert!(gateway.route(&expected_merged).is_some());
        prop_assert!(gateway
            .tick_lines()
            .iter()
            .any(|line| line.contains("skipped mcp_attach")));
    }

    #[test]
    fn prop_mcp_gateway_tick_notification_and_route_pinning(
        tool_a in "[a-z][a-z0-9]{1,8}",
        tool_b in "[a-z][a-z0-9]{1,8}",
        arg_val in any::<i64>(),
    ) {
        prop_assume!(tool_a != tool_b);

        let client = SharedEndpointClient::new();
        client.set_tools("ep://svc", vec![json!({ "name": tool_a.clone() })]);

        let mut entries = BTreeMap::new();
        entries.insert(
            "org/svc".to_owned(),
            McpResolution::Mcp {
                endpoint: "ep://svc".to_owned(),
            },
        );
        let resolver = MapResolver { entries };
        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let _ = registry.attach(&["org/svc"], AttachOrigin::AdminRuntime, &resolver);

        let mut gateway = McpGateway::new(
            registry,
            Box::new(resolver),
            Box::new(client.clone()),
            true,
        );

        // No-op tick reports unchanged.
        prop_assert!(!gateway.tick());
        prop_assert!(gateway.take_notification().is_none());

        // Mutate upstream tools before client sends notifications/initialized.
        client.set_tools(
            "ep://svc",
            vec![
                json!({ "name": tool_a.clone() }),
                json!({ "name": tool_b.clone() }),
            ],
        );
        prop_assert!(gateway.tick());
        prop_assert!(gateway.take_notification().is_none());

        // Once client initializes, the queued notification is delivered exactly once.
        let init_note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        prop_assert!(gateway.handle_line(&init_note.to_string()).is_none());
        let note = gateway.take_notification();
        prop_assert!(note.is_some());
        if let Some(n) = note {
            prop_assert_eq!(
                n.get("method").and_then(Value::as_str),
                Some("notifications/tools/list_changed")
            );
        }
        prop_assert!(gateway.take_notification().is_none());

        // Pin route before detaching; route remains callable after detach tick.
        let merged_a = format!("svc_{tool_a}");
        let pinned = gateway.route(&merged_a);
        prop_assert!(pinned.is_some());
        if let Some(route) = pinned {
            prop_assert_eq!(gateway.registry_mut().detach("org/svc"), Ok(()));
            prop_assert!(gateway.tick());
            prop_assert!(gateway.route(&merged_a).is_none());

            let call_res = gateway.call_route(&route, json!({ "n": arg_val }));
            prop_assert!(call_res.is_ok());
            let recorded = client.take_calls();
            prop_assert_eq!(recorded.len(), 1);
            prop_assert_eq!(recorded[0].0.as_str(), "ep://svc");
            prop_assert_eq!(recorded[0].1.as_str(), tool_a.as_str());
        }
    }

    #[test]
    fn prop_cross_module_world_facts_freshness_and_mcp_gateway_admission(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        world_name in arb_ident(),
        tool_name in "[a-z][a-z0-9]{1,8}",
        epoch in 1_u64..1_000,
        max_age in 10_u64..1_000,
        age in 0_u64..2_000,
        now in 5_000_u64..50_000,
        proto_idx in 0_usize..4,
    ) {
        let platform = sample_platform(plat_seed);
        let (key, facts) = build_valid_facts(
            &platform,
            op_seed,
            world_name.clone(),
            "standard".to_owned(),
            epoch,
            PersistencePolicy::ReplicatedDurable,
            now - 100,
            Some(500),
            1,
        );
        let signed = SignedWorldFacts::sign(facts, &key);
        let facts_ok = signed.verify_and_validate(&platform, Some(epoch - 1)).is_ok();
        prop_assert!(facts_ok);

        let rev_id = InputId::new("world_revocations");
        let req_frontier = Frontier::from_inputs([(rev_id, InputFrontier::relation(epoch))]);
        let mut contracts = NamespaceContracts::new();
        contracts.declare(
            world_name.clone(),
            FreshnessContract::at_least(req_frontier.clone()).with_max_age(max_age),
        );
        let pos = PolicyPosition::confirmed(req_frontier, now - age);
        let freshness_ok = contracts.decide(&world_name, &pos, now).is_served();
        prop_assert_eq!(freshness_ok, age <= max_age);

        let endpoint = format!("ep://{world_name}");
        let client = SharedEndpointClient::new();
        client.set_tools(&endpoint, vec![json!({ "name": tool_name.clone() })]);
        let mut entries = BTreeMap::new();
        entries.insert(
            world_name.clone(),
            McpResolution::Mcp { endpoint },
        );
        let resolver = MapResolver { entries };
        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let _ = registry.attach(&[world_name.as_str()], AttachOrigin::AdminRuntime, &resolver);
        let mut gateway = McpGateway::new(
            registry,
            Box::new(resolver),
            Box::new(client),
            false,
        );

        let asked_proto = PROTOCOL_VERSIONS.get(proto_idx).copied().unwrap_or("1999-01-01");
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": asked_proto },
        });
        let init_resp = gateway.handle_line(&init_req.to_string());
        prop_assert!(init_resp.is_some());
        if let Some(resp) = init_resp {
            let negotiated = resp["result"]["protocolVersion"].as_str();
            let expected = if PROTOCOL_VERSIONS.contains(&asked_proto) {
                asked_proto
            } else {
                PROTOCOL_VERSIONS[0]
            };
            prop_assert_eq!(negotiated, Some(expected));
        }

        let merged = format!("{}_{tool_name}", alias_for(&world_name));
        let route_ok = gateway.route(&merged).is_some();
        prop_assert!(route_ok);
        prop_assert_eq!(facts_ok && freshness_ok && route_ok, age <= max_age);
    }
}
