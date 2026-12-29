//! Property-based tests for `admission_lock`, `world_manifest`, and `embed_coupling`.
//!
//! Run 117 (`034956z`) additive cross-module `proptest` suite (`Refs #20785`, `Refs #4403`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::composition_purity::{CapabilityProfile, profile_purity_level};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::world_caps::{
    MAX_SCHEDULE_HORIZON_MS, PROVIDER_REGISTRY, PurityLevel, default_ceiling_names,
};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, plan, round_trip,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn hex_encode(bytes: &[u8; 32], upper: bool) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        if upper {
            let _ = write!(out, "{b:02X}");
        } else {
            let _ = write!(out, "{b:02x}");
        }
    }
    out
}

fn known_profile(names: &[&str]) -> CapabilityProfile {
    let set: BTreeSet<String> = names.iter().map(|n| (*n).to_owned()).collect();
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set)
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9._-]{0,23}".prop_map(|s| s)
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{1,32}".prop_map(|s| s)
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn arb_scope_name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "join",
        "chat",
        "input",
        "delegate",
        "history",
        "builder",
        "moderator",
    ])
}

fn arb_direction() -> impl Strategy<Value = CouplingDirection> {
    prop::sample::select(vec![
        CouplingDirection::HostToChild,
        CouplingDirection::ChildToHost,
        CouplingDirection::Both,
    ])
}

proptest! {
    #[test]
    fn admission_lock_key_hex_and_verb_bijection(
        agent in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        upper in any::<bool>(),
        bad_len in 0usize..128,
        verb in arb_verb(),
    ) {
        let hex_agent = hex_encode(&agent, upper);
        prop_assert_eq!(decode_key_hex(&hex_agent), Some(agent));
        prop_assert_eq!(validate_lock(&LockExpr::Key(hex_agent.clone())), Ok(()));
        prop_assert_eq!(validate_lock(&LockExpr::Member(hex_agent.clone())), Ok(()));

        let mut facts = AdmissionFacts {
            agent,
            ..AdmissionFacts::default()
        };
        facts.members.insert(agent);

        prop_assert!(evaluate(&LockExpr::Key(hex_agent.clone()), &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&LockExpr::Member(hex_agent), &facts, &NoLocks).admitted);

        if other != agent {
            let hex_other = hex_encode(&other, !upper);
            prop_assert!(!evaluate(&LockExpr::Key(hex_other.clone()), &facts, &NoLocks).admitted);
            prop_assert!(!evaluate(&LockExpr::Member(hex_other), &facts, &NoLocks).admitted);
        }

        if bad_len != 64 {
            let bad = "a".repeat(bad_len);
            prop_assert_eq!(decode_key_hex(&bad), None);
            prop_assert!(matches!(validate_lock(&LockExpr::Key(bad)), Err(LockError::BadKey(_))));
        }

        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert!(!verb.scope().is_empty());
    }

    #[test]
    fn admission_lock_negation_fail_closed_and_bounds(
        scope in arb_scope_name(),
        domain in arb_valid_name(),
        verb in arb_verb(),
        extra_nodes in 1usize..16,
    ) {
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope(scope.to_owned())));
        let err_scope = validate_lock(&neg_scope);
        prop_assert_eq!(err_scope.clone(), Err(LockError::NegatedPresentedFact));
        if let Err(e) = err_scope {
            prop_assert_eq!(e.code(), "lock.negated_presented_fact");
        }

        let neg_indirect = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Lock(
            LockRef { domain, verb },
        )])));
        prop_assert_eq!(
            validate_lock(&neg_indirect),
            Err(LockError::NegatedPresentedFact)
        );

        let mut deep = LockExpr::Const(true);
        for _ in 0..MAX_LOCK_DEPTH {
            deep = LockExpr::Not(Box::new(deep));
        }
        prop_assert_eq!(deep.depth(), MAX_LOCK_DEPTH + 1);
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

        let wide = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES + extra_nodes]);
        prop_assert!(wide.node_count() > MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));

        let oversized_doc = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&oversized_doc), Err(LockError::TooLarge));
    }

    #[test]
    fn admission_lock_monotonicity_and_de_morgan(
        role in arb_valid_name(),
        tag in arb_valid_name(),
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
        scope in arb_scope_name(),
    ) {
        let mut facts = AdmissionFacts::default();
        if has_role {
            facts.roles.insert(role.clone());
        }
        if has_tag {
            facts.tags.insert(tag.clone());
        }

        let expr = LockExpr::AllOf(vec![
            LockExpr::Role(role.clone()),
            LockExpr::Not(Box::new(LockExpr::Tag(tag.clone()))),
        ]);
        prop_assert_eq!(validate_lock(&expr), Ok(()));

        let d1 = evaluate(&expr, &facts, &NoLocks);
        let d2 = evaluate(&LockExpr::Not(Box::new(expr)), &facts, &NoLocks);
        prop_assert_eq!(d1.admitted, has_role && !has_tag);
        prop_assert_eq!(d2.admitted, !d1.admitted);

        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let scope_lock = LockExpr::Scope(scope.to_owned());
        prop_assert!(!evaluate(&scope_lock, &facts, &NoLocks).admitted);
        if let Some(bit) = scope_by_name(scope) {
            facts.scopes = Some(bit);
            prop_assert!(evaluate(&scope_lock, &facts, &NoLocks).admitted);
            facts.scopes = Some(bit.union(WorldScopes::HISTORY));
            prop_assert!(evaluate(&scope_lock, &facts, &NoLocks).admitted);
        }
    }

    #[test]
    fn admission_lock_indirect_cycles_hops_and_missing_fail_closed(
        leaf_admit in any::<bool>(),
        hops in 1usize..=(MAX_INDIRECT_HOPS + 2),
        verb in arb_verb(),
    ) {
        let missing_ref = LockRef {
            domain: "room:missing".to_owned(),
            verb,
        };
        let root_ref = LockRef {
            domain: "room:root".to_owned(),
            verb,
        };
        let missing_lock = LockExpr::Lock(missing_ref);
        prop_assert_eq!(validate_references(&root_ref, &missing_lock, &NoLocks), Ok(()));
        prop_assert!(!evaluate(&missing_lock, &AdmissionFacts::default(), &NoLocks).admitted);

        let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for idx in 1..hops {
            let cur = LockRef {
                domain: format!("room:hop{idx}"),
                verb,
            };
            let next = LockRef {
                domain: format!("room:hop{}", idx + 1),
                verb,
            };
            resolver.insert(cur, LockExpr::Lock(next));
        }
        let leaf = LockRef {
            domain: format!("room:hop{hops}"),
            verb,
        };
        resolver.insert(leaf.clone(), LockExpr::Const(leaf_admit));

        let entry = LockExpr::Lock(LockRef {
            domain: "room:hop1".to_owned(),
            verb,
        });
        let ref_check = validate_references(&root_ref, &entry, &resolver);
        let eval = evaluate(&entry, &AdmissionFacts::default(), &resolver);

        if hops <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(ref_check, Ok(()));
            prop_assert_eq!(eval.admitted, leaf_admit);
        } else {
            prop_assert_eq!(ref_check, Err(LockError::TooManyHops));
            prop_assert!(!eval.admitted);
        }

        // Introduce a cycle back to root_ref at hop1
        resolver.insert(
            LockRef {
                domain: "room:hop1".to_owned(),
                verb,
            },
            LockExpr::Lock(root_ref.clone()),
        );
        prop_assert!(matches!(
            validate_references(&root_ref, &entry, &resolver),
            Err(LockError::Cycle(_))
        ));
    }

    #[test]
    fn admission_lock_doc_roundtrip_and_stored_whitespace_compat(
        verb in arb_verb(),
        role in arb_valid_name(),
        tag in arb_valid_name(),
    ) {
        let doc = format!(
            "[lock.{}]\nall-of = [{{ role = \"{}\" }}, {{ not = {{ tag = \"{}\" }} }}]\n",
            verb.name(),
            role,
            tag
        );
        let parsed = parse_lock_doc(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(locks) = parsed {
            prop_assert!(locks.contains_key(&verb));
        }

        let bad_verb_doc = "[lock.teleport]\nconst = true\n";
        prop_assert!(matches!(
            parse_lock_doc(bad_verb_doc),
            Err(LockError::UnknownVerb(_))
        ));

        let padded = format!(" {role} ");
        if padded.len() <= MAX_NAME_BYTES {
            let lock = LockExpr::Role(padded);
            prop_assert_eq!(validate_lock(&lock), Err(LockError::BadName));
            prop_assert_eq!(validate_stored_lock(&lock), Ok(()));
        }
    }

    #[test]
    fn world_manifest_roundtrip_and_plan_apply_idempotence(
        hash in arb_hex_hash(),
        seed in any::<u64>(),
        grant_mask in 0u8..8,
        ceil_mask in 0u8..8,
        sched_ms in 1u64..10_000_000,
        sched_id in "[a-z][a-z0-9_-]{0,12}",
    ) {
        let caps = ["chat.say", "time.now", "records.read"];
        let mut grants = Vec::new();
        let mut ceiling = Vec::new();
        for (idx, cap) in caps.iter().enumerate() {
            if (grant_mask & (1u8 << idx)) != 0 {
                grants.push((*cap).to_owned());
            }
            if (ceil_mask & (1u8 << idx)) != 0 {
                ceiling.push((*cap).to_owned());
            }
        }
        let mut schedules = BTreeMap::new();
        schedules.insert(sched_id, sched_ms);

        let manifest = WorldManifest {
            module_hash: Some(hash),
            seed: Some(seed),
            grants: Some(grants),
            ceiling: Some(ceiling),
            schedules: Some(schedules),
            ..WorldManifest::default()
        };

        prop_assert!(manifest.validate().is_ok());
        let rt = round_trip(&manifest);
        prop_assert!(rt.is_ok());
        if let Ok(parsed) = rt {
            prop_assert_eq!(parsed, manifest.clone());
        }

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(apply(&steps, &mut state).is_ok());

        let second_plan = plan(&manifest, &state);
        prop_assert!(second_plan.is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");
    }

    #[test]
    fn world_manifest_atomic_apply_rollback_and_horizon(
        hash in arb_hex_hash(),
        seed in any::<u64>(),
        now_ms in any::<u64>(),
        delta_ms in 0u64..=(MAX_SCHEDULE_HORIZON_MS.saturating_mul(2)),
    ) {
        let mut state = WorldState::default();
        let snapshot = state.clone();
        let bad_steps = vec![
            ApplyStep::InstallModule {
                hash: Some(hash),
                source: None,
                seed,
            },
            ApplyStep::ScheduleAt {
                id: "bad-zero".to_owned(),
                at_ms: 0,
            },
        ];
        prop_assert!(apply(&bad_steps, &mut state).is_err());
        prop_assert_eq!(state, snapshot);

        let at_ms = now_ms.saturating_add(delta_ms);
        let horizon = now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS);
        let step = [ApplyStep::ScheduleAt {
            id: "tick".to_owned(),
            at_ms,
        }];
        let res = check_schedule_horizon(&step, now_ms);
        prop_assert_eq!(res.is_ok(), at_ms <= horizon);
    }

    #[test]
    fn world_manifest_fold_reported_ceiling_and_validation_rejects(
        hash in arb_hex_hash(),
        reverse_order in any::<bool>(),
    ) {
        let mut defaults: Vec<String> = default_ceiling_names().into_iter().collect();
        if reverse_order {
            defaults.reverse();
        }
        prop_assert_eq!(fold_reported_ceiling(defaults), None);
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));

        let both = WorldManifest {
            module_hash: Some(hash),
            module_source: Some(PathBuf::from("world.roc")),
            ..WorldManifest::default()
        };
        prop_assert!(both.validate().is_err());
    }

    #[test]
    fn embed_coupling_viewport_vs_data_coupled_and_exfiltration(
        channel_name in arb_valid_name(),
        direction in arb_direction(),
        child_has_egress in any::<bool>(),
    ) {
        let host = known_profile(&["layout.self", "kv.get"]);
        let child = if child_has_egress {
            known_profile(&["http.fetch", "Ui"])
        } else {
            known_profile(&["kv.set", "Ui"])
        };
        let empty_waived = BTreeSet::new();

        let vp = evaluate_embed(&host, &child, &[], &empty_waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert_eq!(
            vp.host_reducer_level,
            profile_purity_level(&host, &PROVIDER_REGISTRY)
        );
        prop_assert!(matches!(vp.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate");
        prop_assert!(vp.exfiltration_warnings.is_empty());
        prop_assert!(vp.admitted());

        let channels = [EmbedChannel::new(&channel_name, direction)];
        let dc = evaluate_embed(&host, &child, &channels, &empty_waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(dc.kind, EmbedKind::DataCoupled);
        prop_assert!(matches!(dc.disclosure, EmbedDisclosure::Union { .. }), "expected Union");
        prop_assert!(dc.admitted());
        let expect_warn = child_has_egress && direction.carries_host_data();
        prop_assert_eq!(!dc.exfiltration_warnings.is_empty(), expect_warn);
        if expect_warn {
            prop_assert_eq!(dc.exfiltration_warnings[0].channel.as_str(), channel_name.as_str());
        }
    }

    #[test]
    fn embed_coupling_fail_closed_unannotated_and_uncertified(
        unknown_cap in "x_unannotated_[a-z]{3,10}",
        waive_it in any::<bool>(),
        host_certified in any::<bool>(),
        child_certified in any::<bool>(),
    ) {
        let mut host = known_profile(&["layout.self"]);
        host.certified = host_certified;

        let mut child_names = BTreeSet::new();
        child_names.insert(unknown_cap.clone());
        let mut child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        child.certified = child_certified;

        prop_assert!(unannotated_names(&child, &PROVIDER_REGISTRY).contains(&unknown_cap));

        let mut waived = BTreeSet::new();
        if waive_it {
            waived.insert(unknown_cap.clone());
        }

        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert!(eval.unannotated.contains(&unknown_cap));
        prop_assert_eq!(eval.envelope_level, PurityLevel::UnscopedImpure);

        let expect_admitted = waive_it && host_certified && child_certified;
        prop_assert_eq!(eval.admitted(), expect_admitted);

        if !waive_it {
            prop_assert!(
                eval.refusals.iter().any(|r| matches!(
                    r,
                    EmbedRefusal::UnannotatedProviders { names } if names.contains(&unknown_cap)
                )),
                "expected UnannotatedProviders refusal"
            );
        }
        if !host_certified {
            prop_assert!(
                eval.refusals.iter().any(|r| matches!(
                    r,
                    EmbedRefusal::UncertifiedScan { side } if side == "host"
                )),
                "expected UncertifiedScan refusal for host"
            );
        }
        if !child_certified {
            prop_assert!(
                eval.refusals.iter().any(|r| matches!(
                    r,
                    EmbedRefusal::UncertifiedScan { side } if side == "child"
                )),
                "expected UncertifiedScan refusal for child"
            );
        }
    }
}
