//! Cross-module property-based tests for `platform_declaration`, `world_agents`,
//! and `roc_cap_req` (`id-caps` audit batch `20261227-214557z`, Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, ParamVal};
use id_caps::cap_profile::CapName;
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    NotPresent, WorldAgents,
};
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;
use serde_json::json;

fn arb_non_pure_purity() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn make_signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_bridge() -> BridgeSession {
    BridgeSession::start(&v1_tool_definitions()).unwrap()
}

fn make_grant(
    agent: [u8; 32],
    world: &str,
    role: &str,
    ceiling_worlds: BTreeSet<String>,
) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: format!("{role}-{}", agent[0]),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}", agent[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from([
                "world.join".to_owned(),
                "world.leave".to_owned(),
                "screen.read".to_owned(),
            ]),
            worlds: ceiling_worlds,
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 32,
                tool_calls: 32,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

fn req_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

proptest! {
    /// Suite 1: `gemini_platform_declaration` and `roc_world_platform_declaration`
    /// sign/verify cleanly, produce distinct 64-char hex digests, enforce
    /// forward-only epochs, and reject any signature or payload tampering.
    #[test]
    fn platform_declaration_sign_verify_digest_and_forward_epoch(
        key_seed in any::<u8>(),
        epoch in 1_u64..10_000_u64,
        prev_epoch in 0_u64..10_000_u64,
        issued_at in 1_000_u64..1_900_000_000_u64,
        flip_idx in 0_usize..64_usize,
    ) {
        let key = make_signing_key(key_seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let gem = gemini_platform_declaration(identity, epoch, issued_at);
        let roc = roc_world_platform_declaration(identity, epoch, issued_at);

        prop_assert_eq!(gem.digest().len(), 64);
        prop_assert_eq!(roc.digest().len(), 64);
        prop_assert_ne!(gem.digest(), roc.digest());
        prop_assert!(gem.component_count() >= 2);
        prop_assert!(roc.capability_count() >= 2);

        let signed_gem = SignedPlatformDeclaration::sign(gem.clone(), &key);
        prop_assert_eq!(signed_gem.digest(), gem.digest());
        prop_assert!(signed_gem.verify_signature().is_ok());

        let check = signed_gem.verify_and_validate(Some(prev_epoch));
        if epoch > prev_epoch {
            prop_assert_eq!(check, Ok(()));
        } else {
            let err = check.unwrap_err();
            prop_assert_eq!(
                err.clone(),
                PlatformRefusal::EpochNotForward {
                    previous: prev_epoch,
                    offered: epoch,
                }
            );
            prop_assert_eq!(err.code(), "epoch_not_forward");
        }

        // Flipping any byte in the signature must fail with BadSignature.
        let mut tampered_sig = signed_gem.clone();
        tampered_sig.signature[flip_idx] ^= 0x01;
        let sig_err = tampered_sig.verify_signature().unwrap_err();
        prop_assert_eq!(sig_err.clone(), PlatformRefusal::BadSignature);
        prop_assert_eq!(sig_err.code(), "bad_signature");

        // Mutating the signed payload after signing must fail verification.
        let mut tampered_body = signed_gem;
        tampered_body.declaration.epoch = epoch.wrapping_add(1);
        prop_assert_eq!(
            tampered_body.verify_signature(),
            Err(PlatformRefusal::BadSignature)
        );
    }

    /// Suite 2: `validate_platform_declaration` rejects unsupported formats,
    /// blank platform names, invalid expiry windows, empty/duplicate lists,
    /// unknown capabilities, and reserved extension mismatches.
    #[test]
    fn platform_declaration_validation_rejects_invalid_fields_and_expiry(
        key_seed in any::<u8>(),
        bad_format in (0_u32..100_u32).prop_filter("non-v1", |v| *v != PLATFORM_FORMAT_VERSION),
        issued_at in 1_000_u64..1_000_000_u64,
        ttl in 1_u64..100_000_u64,
        unknown_cap in "unknown\\.[a-z]{3,12}",
    ) {
        let key = make_signing_key(key_seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let base = gemini_platform_declaration(identity, 1, issued_at);

        // Unsupported format.
        let mut d_fmt = base.clone();
        d_fmt.format_version = bad_format;
        let e_fmt = validate_platform_declaration(&d_fmt, None).unwrap_err();
        prop_assert_eq!(e_fmt.clone(), PlatformRefusal::UnsupportedFormat(bad_format));
        prop_assert_eq!(e_fmt.code(), "unsupported_format");

        // Blank platform name.
        let mut d_name = base.clone();
        d_name.platform = "   ".to_owned();
        let e_name = validate_platform_declaration(&d_name, None).unwrap_err();
        prop_assert_eq!(e_name.clone(), PlatformRefusal::EmptyField("platform"));
        prop_assert_eq!(e_name.code(), "empty_field");

        // Expiry <= issued_at rejected; expiry > issued_at accepted and inclusive at boundary.
        let mut d_exp_bad = base.clone();
        d_exp_bad.expires_at = Some(issued_at);
        let e_exp = validate_platform_declaration(&d_exp_bad, None).unwrap_err();
        prop_assert_eq!(e_exp.clone(), PlatformRefusal::ExpiryNotAfterIssue);
        prop_assert_eq!(e_exp.code(), "expiry_not_after_issue");

        let mut d_exp_ok = base.clone();
        let exp = issued_at + ttl;
        d_exp_ok.expires_at = Some(exp);
        prop_assert_eq!(validate_platform_declaration(&d_exp_ok, None), Ok(()));
        prop_assert!(!d_exp_ok.is_expired_at(exp - 1));
        prop_assert!(d_exp_ok.is_expired_at(exp));
        prop_assert!(!base.is_expired_at(exp + 1_000));

        // Empty components & duplicate component.
        let mut d_empty = base.clone();
        d_empty.components.clear();
        prop_assert_eq!(
            validate_platform_declaration(&d_empty, None),
            Err(PlatformRefusal::EmptyList("components"))
        );

        let mut d_dup = base.clone();
        let first = d_dup.components[0].clone();
        d_dup.components.push(first.clone());
        prop_assert_eq!(
            validate_platform_declaration(&d_dup, None),
            Err(PlatformRefusal::DuplicateEntry(first))
        );

        // Unknown capability rejected.
        let mut d_cap = base.clone();
        d_cap.offered_capabilities.push(unknown_cap.clone());
        let e_cap = validate_platform_declaration(&d_cap, None).unwrap_err();
        prop_assert_eq!(e_cap.clone(), PlatformRefusal::UnknownCapability(unknown_cap));
        prop_assert_eq!(e_cap.code(), "unknown_capability");

        // Reserved extensions mismatch rejected.
        let mut d_res = base;
        d_res.reserved_extensions.pop();
        let e_res = validate_platform_declaration(&d_res, None).unwrap_err();
        prop_assert_eq!(e_res.clone(), PlatformRefusal::ReservedExtensionsMismatch);
        prop_assert_eq!(e_res.code(), "reserved_extensions_mismatch");
    }

    /// Suite 3: `WorldAgents::join` enforces refusal checks (`WrongWorld`,
    /// `OutsideCeiling`, `AlreadyPresent`, `LedgerCheckedOut`) and records a
    /// strictly sequenced `PresenceEvent` for every decision.
    #[test]
    fn world_agents_join_refusal_precedence_and_presence_event_sequencing(
        agent_byte in any::<u8>(),
        world in "[a-z]{3,10}",
        other_world in "[a-z]{3,10}",
        now in 1_000_u64..100_000_u64,
    ) {
        prop_assume!(world != other_world);
        let agent = [agent_byte; 32];
        let mut store = QuotaLedgerStore::new();
        let mut agents = WorldAgents::new(world.clone(), ConcurrencyCaps::none());
        prop_assert_eq!(agents.world(), world.as_str());

        // 1. WrongWorld refusal.
        let wrong_grant = make_grant(
            agent,
            &other_world,
            "worker",
            BTreeSet::from([other_world.clone()]),
        );
        let r1 = agents
            .join(wrong_grant, make_bridge(), make_signing_key(1), &mut store, now)
            .unwrap_err();
        prop_assert_eq!(r1, JoinRefusal::WrongWorld { granted: other_world.clone() });
        prop_assert!(agents.presence().is_empty());

        // 2. OutsideCeiling refusal.
        let outside_grant = make_grant(agent, &world, "worker", BTreeSet::from([other_world]));
        let r2 = agents
            .join(outside_grant, make_bridge(), make_signing_key(2), &mut store, now + 1)
            .unwrap_err();
        prop_assert_eq!(r2, JoinRefusal::OutsideCeiling);

        // 3. LedgerCheckedOut refusal when ledger is already held elsewhere.
        let valid_grant = make_grant(agent, &world, "worker", BTreeSet::from([world.clone()]));
        let held = store
            .open(agent, world.clone(), "worker", valid_grant.quota_class, now + 2)
            .unwrap();
        let r3 = agents
            .join(
                valid_grant.clone(),
                make_bridge(),
                make_signing_key(3),
                &mut store,
                now + 2,
            )
            .unwrap_err();
        prop_assert_eq!(r3, JoinRefusal::LedgerCheckedOut);
        prop_assert!(store.close(held));

        // 4. Valid join succeeds; duplicate join returns AlreadyPresent.
        prop_assert!(
            agents
                .join(
                    valid_grant.clone(),
                    make_bridge(),
                    make_signing_key(4),
                    &mut store,
                    now + 3,
                )
                .is_ok()
        );
        prop_assert_eq!(agents.holding("worker"), 1);
        let r4 = agents
            .join(valid_grant, make_bridge(), make_signing_key(5), &mut store, now + 4)
            .unwrap_err();
        prop_assert_eq!(r4, JoinRefusal::AlreadyPresent);

        // Every decision produced a presence event with seq == index.
        let events = agents.events();
        prop_assert_eq!(events.len(), 5);
        for (idx, ev) in events.iter().enumerate() {
            prop_assert_eq!(ev.seq, idx as u64);
            prop_assert_eq!(ev.world.as_str(), world.as_str());
        }
        prop_assert_eq!(events[0].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
        prop_assert_eq!(events[1].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
        prop_assert_eq!(events[2].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
        prop_assert_eq!(events[3].kind.as_str(), EVENT_AGENT_JOIN);
        prop_assert_eq!(events[4].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
    }

    /// Suite 4: `WorldAgents` enforces `ConcurrencyCaps`, rejects `act` for
    /// absent agents, frees slots on `leave`, and protects sessions on invalid
    /// `refresh_ceiling`.
    #[test]
    fn world_agents_cap_enforcement_leave_slot_release_and_isolation(
        cap in 1_u32..=3_u32,
        base_seed in 10_u8..200_u8,
        now in 1_000_u64..50_000_u64,
    ) {
        let world = "arena";
        let caps = ConcurrencyCaps::none().with("player", cap);
        let mut agents = WorldAgents::new(world, caps);
        let mut store = QuotaLedgerStore::new();

        for i in 0..cap {
            let key = [base_seed.wrapping_add(i as u8); 32];
            let g = make_grant(key, world, "player", BTreeSet::from([world.to_owned()]));
            prop_assert!(
                agents
                    .join(g, make_bridge(), make_signing_key(i as u8 + 1), &mut store, now + u64::from(i))
                    .is_ok()
            );
        }
        prop_assert_eq!(agents.holding("player"), u64::from(cap));

        // Extra agent past cap is refused with RoleAtCap.
        let extra_key = [base_seed.wrapping_add(cap as u8 + 1); 32];
        let extra_grant = make_grant(extra_key, world, "player", BTreeSet::from([world.to_owned()]));
        let cap_err = agents
            .join(
                extra_grant.clone(),
                make_bridge(),
                make_signing_key(99),
                &mut store,
                now + 10,
            )
            .unwrap_err();
        prop_assert_eq!(
            cap_err,
            JoinRefusal::RoleAtCap {
                role: "player".to_owned(),
                cap,
            }
        );

        // Acting for a non-present agent returns NotPresent.
        let act_err = agents.act(&extra_key, "screen.read", &json!({}), now + 11).unwrap_err();
        prop_assert_eq!(act_err, NotPresent { agent_key: extra_key });

        // First agent leaves -> slot freed, EVENT_AGENT_LEAVE recorded, ledger returned.
        let first_key = [base_seed; 32];
        let bad_ceiling = CapabilityCeiling {
            tools: BTreeSet::from(["screen.read".to_owned()]),
            worlds: BTreeSet::from(["other-world".to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        };
        let refresh_res = agents.refresh_ceiling(&first_key, bad_ceiling).unwrap();
        prop_assert!(refresh_res.is_err());

        prop_assert!(agents.leave(&first_key, &mut store, now + 12).is_ok());
        prop_assert_eq!(agents.holding("player"), u64::from(cap - 1));
        prop_assert!(!store.is_checked_out(&first_key, world));
        prop_assert_eq!(
            agents.events().last().unwrap().kind.as_str(),
            EVENT_AGENT_LEAVE
        );

        // Now the previously refused agent can join cleanly.
        prop_assert!(
            agents
                .join(extra_grant, make_bridge(), make_signing_key(100), &mut store, now + 13)
                .is_ok()
        );
        prop_assert_eq!(agents.holding("player"), u64::from(cap));
        prop_assert!(agents.session(&extra_key).is_some());
        prop_assert!(agents.spend(&extra_key, now + 13).is_some());
    }

    /// Suite 5: Empty `CapRequirementsDoc` omits Roc declarations under `L1Pure`
    /// and fails closed under every non-pure `PurityLevel`.
    #[test]
    fn roc_cap_req_pure_empty_and_non_pure_empty_fail_closed(
        non_pure in arb_non_pure_purity(),
    ) {
        let empty = req_doc(&[]);
        prop_assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(
            compose_capability_declarations(&empty, PurityLevel::L1Pure).unwrap(),
            None
        );

        prop_assert!(generate_cap_req(&empty, non_pure).is_err());
        prop_assert!(generate_cap_result(&empty, non_pure).is_err());
        prop_assert!(compose_capability_declarations(&empty, non_pure).is_err());
    }

    /// Suite 6: `roc_cap_req` generation is independent of declaration order and
    /// duplicate atoms, tags are injective (`Req<HEX>` / `Got<HEX>`), and
    /// `CapResult` always includes `Refused({ code : Str })`.
    #[test]
    fn roc_cap_req_order_independence_and_injective_hex_tags(
        reverse in any::<bool>(),
        duplicate in any::<bool>(),
    ) {
        let mut list = if reverse {
            vec!["random.u64", "time.now"]
        } else {
            vec!["time.now", "random.u64"]
        };
        if duplicate {
            list.push("time.now");
        }
        let doc_a = req_doc(&["time.now", "random.u64"]);
        let doc_b = req_doc(&list);

        let composed_a =
            compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure)
                .unwrap()
                .unwrap();
        let composed_b =
            compose_capability_declarations(&doc_b, PurityLevel::UnscopedImpure)
                .unwrap()
                .unwrap();
        prop_assert_eq!(&composed_a, &composed_b);

        let cap_time = CapName::parse("time.now").unwrap();
        let cap_rand = CapName::parse("random.u64").unwrap();
        prop_assert_ne!(request_tag_name(cap_time), request_tag_name(cap_rand));
        prop_assert_ne!(result_tag_name(cap_time), result_tag_name(cap_rand));
        prop_assert!(request_tag_name(cap_time).starts_with("Req"));
        prop_assert!(result_tag_name(cap_time).starts_with("Got"));
        prop_assert!(composed_a.has_request_tag(cap_time));
        prop_assert!(composed_a.has_request_tag(cap_rand));
        prop_assert!(composed_a.has_result_tag(cap_time));
        prop_assert!(composed_a.has_result_tag(cap_rand));
        prop_assert!(composed_a.cap_result.contains("Refused({ code : Str })"), "expected cap_result to contain the Str refusal tag");
    }

    /// Suite 7: `roc_cap_req` fails closed on choice expressions (`AnyOf` /
    /// `Prefer`), scoped parameters, purity violations, and providers without
    /// typed scalar result schemas (never emitting a partial pair).
    #[test]
    fn roc_cap_req_refuses_choice_scoped_purity_and_partial_pairs(
        use_prefer in any::<bool>(),
        param_key in "[a-z]{2,8}",
        param_val in "[a-z0-9]{1,8}",
    ) {
        let choice_expr = if use_prefer {
            CapExpr::Prefer(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")])
        } else {
            CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")])
        };
        let choice_doc = CapRequirementsDoc {
            schema_version: 1,
            required: choice_expr,
            optional: Vec::new(),
        };
        prop_assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&choice_doc, PurityLevel::UnscopedImpure).is_err());

        let mut params = BTreeMap::new();
        params.insert(param_key, ParamVal::Str(param_val));
        let scoped_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("time.now", params),
            optional: Vec::new(),
        };
        prop_assert!(generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure).is_err());

        // Purity violation: impure provider under L1Pure fails closed.
        let time_doc = req_doc(&["time.now"]);
        prop_assert!(generate_cap_req(&time_doc, PurityLevel::L1Pure).is_err());
        prop_assert!(compose_capability_declarations(&time_doc, PurityLevel::L1Pure).is_err());

        // Provider without scalar result schema fails composition atomically.
        let fetch_doc = req_doc(&["http.fetch"]);
        prop_assert!(generate_cap_result(&fetch_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&fetch_doc, PurityLevel::UnscopedImpure).is_err());
    }

    /// Suite 8: `ConcurrencyCaps` serde JSON round-trip preserves caps, rejects
    /// unknown fields, and `WorldAgents::set_caps` governs future joins without
    /// evicting already-present agents.
    #[test]
    fn world_agents_concurrency_caps_serde_and_dynamic_update(
        role in "[a-z]{2,10}",
        cap_a in 1_u32..=10_u32,
        cap_b in 0_u32..=5_u32,
        now in 1_000_u64..10_000_u64,
    ) {
        let caps = ConcurrencyCaps::none().with(role.clone(), cap_a);
        prop_assert_eq!(caps.cap(&role), Some(cap_a));
        prop_assert_eq!(caps.cap("uncapped-role"), None);

        let encoded = serde_json::to_string(&caps).unwrap();
        let decoded: ConcurrencyCaps = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, caps.clone());

        let mut val = serde_json::to_value(&caps).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), json!(1));
        prop_assert!(serde_json::from_value::<ConcurrencyCaps>(val).is_err());

        // Dynamic cap tightening to 0 must not evict an already-present agent,
        // but must block a subsequent join.
        let world = "w-caps";
        let mut agents = WorldAgents::new(world, ConcurrencyCaps::none().with(role.clone(), 2));
        let mut store = QuotaLedgerStore::new();
        let g1 = make_grant([11; 32], world, &role, BTreeSet::from([world.to_owned()]));
        prop_assert!(agents.join(g1, make_bridge(), make_signing_key(11), &mut store, now).is_ok());

        agents.set_caps(ConcurrencyCaps::none().with(role.clone(), cap_b));
        prop_assert_eq!(agents.caps().cap(&role), Some(cap_b));
        prop_assert_eq!(agents.holding(&role), 1);

        let g2 = make_grant([12; 32], world, &role, BTreeSet::from([world.to_owned()]));
        let res = agents.join(g2, make_bridge(), make_signing_key(12), &mut store, now + 1);
        if cap_b <= 1 {
            prop_assert_eq!(
                res,
                Err(JoinRefusal::RoleAtCap {
                    role: role.clone(),
                    cap: cap_b,
                })
            );
        } else {
            prop_assert!(res.is_ok());
        }
    }

    /// Suite 9: Cross-module alignment — scalar request surfaces composed by
    /// `roc_cap_req` are offered by `roc_world_platform_declaration`, verify
    /// under `SignedPlatformDeclaration`, and remain disjoint from `gemini`'s
    /// presentation-only capabilities.
    #[test]
    fn xmod_roc_world_platform_declaration_and_roc_cap_req_alignment(
        key_seed in any::<u8>(),
        epoch in 1_u64..1_000_u64,
        issued_at in 1_000_u64..1_900_000_000_u64,
        include_time in any::<bool>(),
        include_rand in any::<bool>(),
    ) {
        let key = make_signing_key(key_seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let roc_decl = roc_world_platform_declaration(identity, epoch, issued_at);
        let gem_decl = gemini_platform_declaration(identity, epoch, issued_at);

        let signed_roc = SignedPlatformDeclaration::sign(roc_decl.clone(), &key);
        prop_assert_eq!(signed_roc.verify_and_validate(None), Ok(()));
        prop_assert_eq!(roc_decl.reserved_extensions.len(), RESERVED_EXTENSIONS.len());
        prop_assert!(roc_decl.provides_component("roc-cap"));
        prop_assert!(!roc_decl.offers_capability("layout.self"));
        prop_assert!(gem_decl.offers_capability("layout.self"));

        let mut selected: Vec<&str> = Vec::new();
        if include_time {
            selected.push("time.now");
        }
        if include_rand {
            selected.push("random.u64");
        }
        let doc = req_doc(&selected);
        if selected.is_empty() {
            prop_assert_eq!(
                compose_capability_declarations(&doc, PurityLevel::L1Pure).unwrap(),
                None
            );
        } else {
            let decls = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure)
                .unwrap()
                .unwrap();
            for cap in &selected {
                prop_assert!(roc_decl.offers_capability(cap));
                prop_assert!(!gem_decl.offers_capability(cap));
                let parsed = CapName::parse(cap).unwrap();
                prop_assert!(decls.has_request_tag(parsed));
                prop_assert!(decls.has_result_tag(parsed));
            }
        }
    }
}
