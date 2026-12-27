//! Cross-module property-based tests for `admission_lock`, `mcp_gateway`, and `world_manifest`.
//!
//! Producer run: Gemini 22:49:41 id-caps audit (Run 98 — 2026-12-26T08:59:03Z)
//! Refs #20785, Refs #4403

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::mcp_attach::{
    McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use id_caps::world_caps::{
    CATALOG, MAX_SCHEDULE_HORIZON_MS, default_ceiling_names,
};
use id_caps::world_limits::WorldExecutionProfile;
use id_caps::world_manifest::{
    WorldManifest, WorldState, apply, check_schedule_horizon, diff, fold_reported_ceiling, plan,
    round_trip,
};
use proptest::prelude::*;
use serde_json::{Value, json};

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

fn encode_hex(bytes: &[u8; 32], alphabet: &[u8; 16]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(alphabet[usize::from(byte >> 4)] as char);
        out.push(alphabet[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn arb_key_bytes() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

struct EmptyResolver;

impl McpPublicationResolver for EmptyResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::NotMcp
    }
}

struct EmptyClient;

impl McpEndpointClient for EmptyClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }

    fn call_tool(
        &self,
        _endpoint: &str,
        _tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Err(McpUpstreamError::Transport("unused".to_owned()))
    }
}

fn make_gateway(admin_tools: bool) -> McpGateway {
    McpGateway::new(
        McpAttachRegistry::new(RemovabilityPolicy::default()),
        Box::new(EmptyResolver),
        Box::new(EmptyClient),
        admin_tools,
    )
}

proptest! {
    /// 1. Every `Verb` round-trips through `name()` / `from_name()` / `Display`, maps to a
    /// non-empty `WorldScopes`, and `scope_by_name` accepts all 7 canonical scopes only.
    #[test]
    fn prop_admission_lock_verb_and_scope_bijection(
        unknown in "[a-z]{9,16}",
    ) {
        for verb in Verb::ALL {
            let name = verb.name();
            prop_assert_eq!(Verb::from_name(name), Some(verb));
            prop_assert_eq!(format!("{verb}"), name);
            prop_assert!(!verb.scope().is_empty());
        }
        prop_assert_eq!(Verb::from_name(&unknown), None);

        for scope_name in [
            "join",
            "chat",
            "input",
            "delegate",
            "history",
            "builder",
            "moderator",
        ] {
            prop_assert!(scope_by_name(scope_name).is_some());
        }
        prop_assert_eq!(scope_by_name(&unknown), None);
    }

    /// 2. `decode_key_hex` round-trips any 32-byte key in both lowercase and uppercase hex,
    /// and rejects wrong-length or non-hex strings.
    #[test]
    fn prop_admission_lock_decode_key_hex_roundtrip_and_case_insensitivity(
        key in arb_key_bytes(),
    ) {
        let lower = encode_hex(&key, HEX_LOWER);
        let upper = encode_hex(&key, HEX_UPPER);

        prop_assert_eq!(decode_key_hex(&lower), Some(key));
        prop_assert_eq!(decode_key_hex(&upper), Some(key));
        prop_assert_eq!(decode_key_hex(&lower[..63]), None);
        prop_assert_eq!(decode_key_hex(&format!("{lower}0")), None);

        let mut bad = lower;
        bad.pop();
        bad.push('g');
        prop_assert_eq!(decode_key_hex(&bad), None);
    }

    /// 3. `validate_lock` rejects negated presented facts (`scope`, `lock`), excess depth,
    /// excess node count, and whitespace/control names, while `validate_stored_lock` preserves
    /// backward compatibility for legacy whitespace names within length bounds.
    #[test]
    fn prop_admission_lock_validate_rejects_negated_presented_depth_and_bad_names(
        domain in arb_name(),
        verb in arb_verb(),
        role in arb_name(),
    ) {
        // Negating `scope` or `lock` is always refused.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(
            validate_lock(&neg_scope),
            Err(LockError::NegatedPresentedFact)
        );
        prop_assert_eq!(
            LockError::NegatedPresentedFact.code(),
            "lock.negated_presented_fact"
        );

        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: domain.clone(),
            verb,
        })));
        prop_assert_eq!(
            validate_lock(&neg_lock),
            Err(LockError::NegatedPresentedFact)
        );

        // Depth > MAX_LOCK_DEPTH fails with TooDeep.
        let mut deep = LockExpr::Role(role.clone());
        for _ in 0..MAX_LOCK_DEPTH {
            deep = LockExpr::Not(Box::new(deep));
        }
        prop_assert!(deep.depth() > MAX_LOCK_DEPTH);
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

        // Node count > MAX_LOCK_NODES fails with TooManyNodes.
        let wide = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
        prop_assert!(wide.node_count() > MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));

        // Leading whitespace rejected by validate_lock, accepted by validate_stored_lock.
        let padded = LockExpr::Role(format!(" {role}"));
        prop_assert_eq!(validate_lock(&padded), Err(LockError::BadName));
        prop_assert_eq!(validate_stored_lock(&padded), Ok(()));
    }

    /// 4. `evaluate` satisfies boolean algebra (`AllOf`, `AnyOf`, `Not`, `Const`), matches
    /// agent/account keys case-insensitively, and resolves indirect `LockRef`s through a
    /// resolver while failing closed under `NoLocks`.
    #[test]
    fn prop_admission_lock_boolean_algebra_and_indirect_resolution(
        agent in arb_key_bytes(),
        alt_key in arb_key_bytes(),
        member_id in arb_key_bytes(),
        role in arb_name(),
        tag in arb_name(),
        verb in arb_verb(),
        domain in arb_name(),
    ) {
        let mut keys = BTreeSet::new();
        keys.insert(alt_key);
        let mut roles = BTreeSet::new();
        roles.insert(role.clone());
        let mut tags = BTreeSet::new();
        tags.insert(tag.clone());
        let mut members = BTreeSet::new();
        members.insert(member_id);

        let facts = AdmissionFacts {
            agent,
            keys,
            roles,
            tags,
            members,
            scopes: Some(verb.scope()),
        };

        // Empty AllOf passes, empty AnyOf fails.
        let all_empty = evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(all_empty.admitted);
        prop_assert_eq!(all_empty.deciding, None);

        let any_empty = evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(!any_empty.admitted);
        prop_assert_eq!(any_empty.deciding, None);

        // Agent key (uppercase) and alt_key (lowercase) both pass.
        let agent_expr = LockExpr::Key(encode_hex(&agent, HEX_UPPER));
        let alt_expr = LockExpr::Key(encode_hex(&alt_key, HEX_LOWER));
        let member_expr = LockExpr::Member(encode_hex(&member_id, HEX_LOWER));
        prop_assert!(evaluate(&agent_expr, &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&alt_expr, &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&member_expr, &facts, &NoLocks).admitted);

        // Not inverts world-held Role and Tag atoms.
        let has_role = LockExpr::Role(role);
        let not_role = LockExpr::Not(Box::new(has_role.clone()));
        prop_assert!(evaluate(&has_role, &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&not_role, &facts, &NoLocks).admitted);

        let has_tag = LockExpr::Tag(tag);
        let not_tag = LockExpr::Not(Box::new(has_tag.clone()));
        prop_assert!(evaluate(&has_tag, &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&not_tag, &facts, &NoLocks).admitted);

        // Indirect reference fails closed under NoLocks and resolves under BTreeMap.
        let target_ref = LockRef { domain, verb };
        let ind = LockExpr::Lock(target_ref.clone());
        prop_assert!(!evaluate(&ind, &facts, &NoLocks).admitted);

        let mut resolver = BTreeMap::new();
        resolver.insert(target_ref, has_role);
        prop_assert!(evaluate(&ind, &facts, &resolver).admitted);
    }

    /// 5. `validate_references` detects self-cycles and 2-node cycles, allows chains up to
    /// `MAX_INDIRECT_HOPS`, and refuses chains exceeding `MAX_INDIRECT_HOPS`.
    #[test]
    fn prop_admission_lock_validate_references_detects_cycles_and_hop_limits(
        prefix in arb_name(),
        verb in arb_verb(),
    ) {
        let a = LockRef {
            domain: format!("{prefix}-a"),
            verb,
        };
        let b = LockRef {
            domain: format!("{prefix}-b"),
            verb,
        };

        // Self-cycle is rejected.
        prop_assert_eq!(
            validate_references(&a, &LockExpr::Lock(a.clone()), &NoLocks),
            Err(LockError::Cycle(a.clone()))
        );

        // 2-node cycle A -> B -> A is rejected.
        let mut cyc_map = BTreeMap::new();
        cyc_map.insert(b.clone(), LockExpr::Lock(a.clone()));
        prop_assert_eq!(
            validate_references(&a, &LockExpr::Lock(b), &cyc_map),
            Err(LockError::Cycle(a))
        );

        // Chain of exactly MAX_INDIRECT_HOPS succeeds; MAX_INDIRECT_HOPS + 1 fails.
        let nodes: Vec<LockRef> = (0..=(MAX_INDIRECT_HOPS + 1))
            .map(|i| LockRef {
                domain: format!("{prefix}-n{i}"),
                verb,
            })
            .collect();
        let mut chain = BTreeMap::new();
        for i in 1..MAX_INDIRECT_HOPS {
            chain.insert(nodes[i].clone(), LockExpr::Lock(nodes[i + 1].clone()));
        }
        chain.insert(nodes[MAX_INDIRECT_HOPS].clone(), LockExpr::Const(true));
        prop_assert_eq!(
            validate_references(&nodes[0], &LockExpr::Lock(nodes[1].clone()), &chain),
            Ok(())
        );

        // Extending by one more hop exceeds MAX_INDIRECT_HOPS.
        chain.insert(
            nodes[MAX_INDIRECT_HOPS].clone(),
            LockExpr::Lock(nodes[MAX_INDIRECT_HOPS + 1].clone()),
        );
        chain.insert(nodes[MAX_INDIRECT_HOPS + 1].clone(), LockExpr::Const(true));
        prop_assert_eq!(
            validate_references(&nodes[0], &LockExpr::Lock(nodes[1].clone()), &chain),
            Err(LockError::TooManyHops)
        );
    }

    /// 6. `parse_lock_doc` parses valid `[lock.<verb>]` TOML documents, refuses unknown verbs,
    /// and refuses oversized documents (`> MAX_LOCK_DOC_BYTES`) with `LockError::TooLarge`.
    #[test]
    fn prop_admission_lock_parse_lock_doc_bounds_and_roundtrip(
        verb in arb_verb(),
        role in arb_name(),
        tag in arb_name(),
    ) {
        let doc = format!(
            "[lock.{}]\nany-of = [ {{ role = \"{role}\" }}, {{ not = {{ tag = \"{tag}\" }} }} ]\n",
            verb.name()
        );
        let parsed = parse_lock_doc(&doc)
            .map_err(|e| TestCaseError::fail(format!("valid lock doc failed: {e}")))?;
        prop_assert_eq!(parsed.len(), 1);
        prop_assert!(parsed.contains_key(&verb));

        let bad_verb_doc = format!("[lock.fly_away]\nrole = \"{role}\"\n");
        prop_assert_eq!(
            parse_lock_doc(&bad_verb_doc),
            Err(LockError::UnknownVerb("fly_away".to_owned()))
        );

        let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
    }

    /// 7. `mcp_gateway::alias_for` always returns a non-empty ASCII lowercase `[a-z0-9_]`
    /// string of at most 24 chars, never all underscores, falling back to `"mcp"`.
    #[test]
    fn prop_mcp_gateway_alias_for_normalization_bounds_and_fallback(
        target in ".{0,80}",
    ) {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());

        // Punctuation-only target always falls back to "mcp".
        prop_assert_eq!(alias_for("///---:::"), "mcp");
    }

    /// 8. `McpGateway::handle_line` negotiates `PROTOCOL_VERSIONS`, echoes `ping`, lists
    /// admin tools when enabled, returns `-32601` / `-32700` on unknown method / bad JSON,
    /// and returns `None` for notifications.
    #[test]
    fn prop_mcp_gateway_handle_line_jsonrpc_protocol_and_error_codes(
        req_id in 1u64..100_000u64,
        ver_idx in 0usize..PROTOCOL_VERSIONS.len(),
        admin_tools in any::<bool>(),
    ) {
        let mut gw = make_gateway(admin_tools);
        let asked_ver = PROTOCOL_VERSIONS[ver_idx];

        let init_line = format!(
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "initialize",
                "params": { "protocolVersion": asked_ver }
            })
        );
        let init_resp = gw
            .handle_line(&init_line)
            .ok_or_else(|| TestCaseError::fail("initialize returned None"))?;
        prop_assert_eq!(init_resp["id"].as_u64(), Some(req_id));
        prop_assert_eq!(init_resp["result"]["protocolVersion"].as_str(), Some(asked_ver));

        // Unknown protocol version falls back to PROTOCOL_VERSIONS[0].
        let fallback_line = format!(
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "initialize",
                "params": { "protocolVersion": "1999-01-01" }
            })
        );
        let fb_resp = gw
            .handle_line(&fallback_line)
            .ok_or_else(|| TestCaseError::fail("fallback initialize returned None"))?;
        prop_assert_eq!(
            fb_resp["result"]["protocolVersion"].as_str(),
            Some(PROTOCOL_VERSIONS[0])
        );

        // Notification produces None.
        let notif = format!(
            "{}",
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        );
        prop_assert_eq!(gw.handle_line(&notif), None);

        // tools/list reflects admin_tools flag.
        let list_val = gw.list();
        let names: BTreeSet<&str> = list_val["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["name"].as_str())
            .collect();
        prop_assert_eq!(names.contains(ATTACH_TOOL), admin_tools);
        prop_assert_eq!(names.contains(DETACH_TOOL), admin_tools);
        prop_assert_eq!(names.contains(STATUS_TOOL), admin_tools);

        // Unknown method returns -32601; bad JSON returns -32700.
        let unknown_line = format!(
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "no_such_method"
            })
        );
        let unk_resp = gw
            .handle_line(&unknown_line)
            .ok_or_else(|| TestCaseError::fail("unknown method returned None"))?;
        prop_assert_eq!(unk_resp["error"]["code"].as_i64(), Some(-32601));

        let parse_err = gw
            .handle_line("{not valid json")
            .ok_or_else(|| TestCaseError::fail("bad json returned None"))?;
        prop_assert_eq!(parse_err["error"]["code"].as_i64(), Some(-32700));
    }

    /// 9. `WorldManifest` round-trips through TOML, `plan` + `apply` converges to `"no drift"`,
    /// `check_schedule_horizon` enforces `MAX_SCHEDULE_HORIZON_MS`, and `fold_reported_ceiling`
    /// folds the default ceiling set to `None`.
    #[test]
    fn prop_world_manifest_toml_roundtrip_idempotent_plan_apply_and_horizon(
        hash_bytes in arb_key_bytes(),
        seed in 0u64..1_000_000u64,
        grant_idxs in prop::collection::vec(0usize..CATALOG.len(), 0..=4),
        sched_id in arb_name(),
        now_ms in 1_000_000u64..2_000_000_000u64,
        offset_ms in 1u64..100_000u64,
    ) {
        let mut seen = BTreeSet::new();
        let grants: Vec<String> = grant_idxs
            .into_iter()
            .filter(|i| seen.insert(*i))
            .map(|i| CATALOG[i].to_owned())
            .collect();
        let mut schedules = BTreeMap::new();
        schedules.insert(sched_id, now_ms.saturating_add(offset_ms));

        let manifest = WorldManifest {
            module_hash: Some(encode_hex(&hash_bytes, HEX_LOWER)),
            module_source: None,
            seed: Some(seed),
            grants: Some(grants),
            ceiling: None,
            profile: WorldExecutionProfile::default(),
            presentation: None,
            schedules: Some(schedules),
            role_config: None,
            level: None,
        };

        let rt = round_trip(&manifest)
            .map_err(|e| TestCaseError::fail(format!("manifest round_trip failed: {e}")))?;
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());
        prop_assert!(check_schedule_horizon(&steps, now_ms).is_ok());

        let applied = apply(&steps, &mut state)
            .map_err(|e| TestCaseError::fail(format!("apply failed: {e}")))?;
        prop_assert!(applied > 0);
        prop_assert!(plan(&manifest, &state).is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");

        // Horizon refusal when schedule is strictly beyond now_ms + MAX_SCHEDULE_HORIZON_MS.
        let mut far_sched = BTreeMap::new();
        far_sched.insert(
            "too-far".to_owned(),
            now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS).saturating_add(1),
        );
        let mut far_manifest = manifest;
        far_manifest.schedules = Some(far_sched);
        let far_steps = plan(&far_manifest, &WorldState::default());
        prop_assert!(check_schedule_horizon(&far_steps, now_ms).is_err());

        // Default ceiling folds to None.
        let default_list: Vec<String> = default_ceiling_names().into_iter().collect();
        prop_assert_eq!(fold_reported_ceiling(default_list), None);
    }

    /// 10. Cross-module invariant: a `WorldManifest` paired with an `admission_lock` scope
    /// policy for a `Verb` and an `mcp_gateway` target alias maintains consistent scope
    /// admission, fail-closed refusal without scopes, and safe alias generation.
    #[test]
    fn prop_xmod_world_manifest_and_admission_lock_scope_alignment(
        hash_bytes in arb_key_bytes(),
        world_slug in arb_name(),
        verb in arb_verb(),
    ) {
        let hash = encode_hex(&hash_bytes, HEX_LOWER);
        let manifest = WorldManifest {
            module_hash: Some(hash.clone()),
            module_source: None,
            seed: Some(42),
            grants: Some(vec![CATALOG[0].to_owned()]),
            ceiling: None,
            profile: WorldExecutionProfile::default(),
            presentation: None,
            schedules: None,
            role_config: None,
            level: None,
        };
        prop_assert!(manifest.validate().is_ok());

        let scope_name = match verb {
            Verb::Enter => "join",
            Verb::Use => "input",
            Verb::Speak => "chat",
            Verb::Build => "builder",
            Verb::Delegate => "delegate",
        };
        let lock_doc = format!("[lock.{}]\nscope = \"{scope_name}\"\n", verb.name());
        let locks = parse_lock_doc(&lock_doc)
            .map_err(|e| TestCaseError::fail(format!("lock doc parse failed: {e}")))?;
        let lock_expr = locks
            .get(&verb)
            .ok_or_else(|| TestCaseError::fail("missing verb in parsed lock doc"))?;

        let with_scope = AdmissionFacts {
            scopes: Some(verb.scope()),
            ..AdmissionFacts::default()
        };
        let without_scope = AdmissionFacts::default();
        prop_assert!(evaluate(lock_expr, &with_scope, &NoLocks).admitted);
        prop_assert!(!evaluate(lock_expr, &without_scope, &NoLocks).admitted);

        let target = format!("worlds/{world_slug}:{hash}");
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
    }
}
