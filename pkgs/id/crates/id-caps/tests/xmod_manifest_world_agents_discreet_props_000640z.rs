//! Cross-module property-based tests for `session_synth::manifest`,
//! `world_agents`, and `factory_discreetness` invariants (Run 113 / `000640z`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, SenseKeyRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::session_synth::manifest::{StorageAccessMode, StorageScopeKind, StorageScopePolicy};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_agents::{
    AgentPresence, ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE,
    JoinRefusal, NotPresent, PresenceEvent, WorldAgents,
};
use id_caps::world_caps::{ImpurityKind, PurityLevel};
use proptest::prelude::*;

fn scope_kind_strategy() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn access_mode_strategy() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn storage_policy_strategy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        scope_kind_strategy(),
        access_mode_strategy(),
        prop::option::of(1u64..=1_000_000_000u64),
        prop::option::of(1u64..=100_000u64),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.-]{1,16}"
}

fn non_ambient_impurity_strategy() -> impl Strategy<Value = ImpurityKind> {
    prop_oneof![
        Just(ImpurityKind::Nondeterministic),
        Just(ImpurityKind::StateWrite),
        Just(ImpurityKind::ExternalIo),
        Just(ImpurityKind::CrossAppBridge),
        Just(ImpurityKind::Unknown),
    ]
}

proptest! {
    #[test]
    fn storage_scope_kind_and_mode_wire_roundtrip_and_total_order(
        kind in scope_kind_strategy(),
        mode in access_mode_strategy(),
        unknown in "[A-Z]{2,8}",
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(kind.wire_name()), Some(kind));
        prop_assert_eq!(StorageScopeKind::from_wire_name(&unknown), None);

        prop_assert_eq!(StorageAccessMode::from_wire_name(mode.wire_name()), Some(mode));
        prop_assert_eq!(StorageAccessMode::from_wire_name(&unknown), None);

        prop_assert!(StorageScopeKind::PerWorldUser < StorageScopeKind::PerWorld);
        prop_assert!(StorageScopeKind::PerWorld < StorageScopeKind::PerUser);
        prop_assert!(StorageAccessMode::Ro < StorageAccessMode::Rw);
    }

    #[test]
    fn storage_scope_policy_narrow_is_commutative_associative_idempotent_semilattice(
        a in storage_policy_strategy(),
        b in storage_policy_strategy(),
        c in storage_policy_strategy(),
    ) {
        // Idempotence.
        prop_assert_eq!(a.narrow(&a), a.clone());

        // Commutativity.
        let ab = a.narrow(&b);
        let ba = b.narrow(&a);
        prop_assert_eq!(ab.clone(), ba);

        // Associativity.
        prop_assert_eq!(ab.narrow(&c), a.narrow(&b.narrow(&c)));

        // Monotonicity on scope and mode.
        prop_assert!(ab.scope <= a.scope);
        prop_assert!(ab.scope <= b.scope);
        prop_assert!(ab.mode <= a.mode);
        prop_assert!(ab.mode <= b.mode);

        // Disclosure matches deterministic Track D §4.2 format.
        prop_assert_eq!(ab.disclosure.clone(), ab.default_disclosure());
        prop_assert!(ab.disclosure.contains(ab.scope.wire_name()));
    }

    #[test]
    fn storage_scope_policy_partition_digest_isolation_invariants(
        world_a in ident_strategy(),
        world_b in ident_strategy(),
        pk_a in prop::array::uniform32(any::<u8>()),
        pk_b in prop::array::uniform32(any::<u8>()),
        mode in access_mode_strategy(),
    ) {
        prop_assume!(world_a != world_b);
        prop_assume!(pk_a != pk_b);

        let per_world_user = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, mode, None, None);
        let per_world = StorageScopePolicy::new(StorageScopeKind::PerWorld, mode, None, None);
        let per_user = StorageScopePolicy::new(StorageScopeKind::PerUser, mode, None, None);

        // PerWorld is invariant to user_pk, sensitive to world_id.
        prop_assert_eq!(
            per_world.partition_digest(&world_a, &pk_a),
            per_world.partition_digest(&world_a, &pk_b)
        );
        prop_assert_ne!(
            per_world.partition_digest(&world_a, &pk_a),
            per_world.partition_digest(&world_b, &pk_a)
        );

        // PerUser is invariant to world_id, sensitive to user_pk.
        prop_assert_eq!(
            per_user.partition_digest(&world_a, &pk_a),
            per_user.partition_digest(&world_b, &pk_a)
        );
        prop_assert_ne!(
            per_user.partition_digest(&world_a, &pk_a),
            per_user.partition_digest(&world_a, &pk_b)
        );

        // PerWorldUser is sensitive to both world_id and user_pk, and domain-separated from other scopes.
        let pwu_aa = per_world_user.partition_digest(&world_a, &pk_a);
        prop_assert_ne!(pwu_aa, per_world_user.partition_digest(&world_b, &pk_a));
        prop_assert_ne!(pwu_aa, per_world_user.partition_digest(&world_a, &pk_b));
        prop_assert_ne!(pwu_aa, per_world.partition_digest(&world_a, &pk_a));
        prop_assert_ne!(pwu_aa, per_user.partition_digest(&world_a, &pk_a));
    }

    #[test]
    fn storage_scope_policy_serde_roundtrip_and_deny_unknown_fields(
        policy in storage_policy_strategy(),
    ) {
        let encoded = serde_json::to_string(&policy);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<StorageScopePolicy, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(policy));

            if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
                }
                let bad: Result<StorageScopePolicy, _> = serde_json::from_value(val);
                prop_assert!(bad.is_err());
            }
        }
    }

    #[test]
    fn world_agents_concurrency_caps_builder_lookup_and_deny_unknown_fields(
        entries in prop::collection::btree_map(ident_strategy(), 0u32..=128u32, 0..=6),
        missing_role in ident_strategy(),
    ) {
        let mut caps = ConcurrencyCaps::none();
        for (role, max) in &entries {
            caps = caps.with(role.clone(), *max);
        }
        for (role, max) in &entries {
            prop_assert_eq!(caps.cap(role), Some(*max));
        }
        if !entries.contains_key(&missing_role) {
            prop_assert_eq!(caps.cap(&missing_role), None);
        }

        let encoded = serde_json::to_string(&caps);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<ConcurrencyCaps, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(caps));
        }

        let bad_json = r#"{"per_role":{},"extra_field":1}"#;
        let bad: Result<ConcurrencyCaps, _> = serde_json::from_str(bad_json);
        prop_assert!(bad.is_err());
    }

    #[test]
    fn world_agents_empty_world_accessors_set_caps_and_not_present_errors(
        world_id in ident_strategy(),
        role in ident_strategy(),
        cap_val in 0u32..=64u32,
        agent_key in prop::array::uniform32(any::<u8>()),
        now in 0u64..=10_000_000u64,
    ) {
        let mut agents = WorldAgents::new(world_id.clone(), ConcurrencyCaps::none());
        prop_assert_eq!(agents.world(), world_id.as_str());
        prop_assert_eq!(agents.holding(&role), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.events().is_empty());
        prop_assert!(agents.session(&agent_key).is_none());
        prop_assert!(agents.spend(&agent_key, now).is_none());

        agents.set_caps(ConcurrencyCaps::none().with(role.clone(), cap_val));
        prop_assert_eq!(agents.caps().cap(&role), Some(cap_val));

        let act_res = agents.act(&agent_key, "world.ping", &serde_json::json!({}), now);
        prop_assert_eq!(act_res, Err(NotPresent { agent_key }));

        let mut store = QuotaLedgerStore::default();
        let leave_res = agents.leave(&agent_key, &mut store, now);
        prop_assert_eq!(leave_res, Err(NotPresent { agent_key }));
        prop_assert!(agents.events().is_empty());
    }

    #[test]
    fn world_agents_presence_event_and_agent_presence_serde_roundtrip_and_deny_unknown(
        seq in 0u64..=10_000u64,
        kind_idx in 0u8..3u8,
        world in ident_strategy(),
        agent_key in prop::array::uniform32(any::<u8>()),
        agent_label in ident_strategy(),
        owner in ident_strategy(),
        role in ident_strategy(),
        at in 0u64..=2_000_000_000u64,
    ) {
        let (kind, refusal) = match kind_idx {
            0 => (EVENT_AGENT_JOIN.to_owned(), None),
            1 => (
                EVENT_AGENT_JOIN_REFUSED.to_owned(),
                Some(JoinRefusal::RoleAtCap {
                    role: role.clone(),
                    cap: 2,
                }),
            ),
            _ => (EVENT_AGENT_LEAVE.to_owned(), None),
        };
        let ev = PresenceEvent {
            seq,
            kind,
            world,
            agent_key,
            agent_label: agent_label.clone(),
            owner: owner.clone(),
            role: role.clone(),
            refusal,
            at,
        };
        let encoded = serde_json::to_string(&ev);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<PresenceEvent, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(ev));
        }

        let presence = AgentPresence {
            agent_key,
            agent_label,
            owner,
            role,
        };
        let p_encoded = serde_json::to_string(&presence);
        prop_assert!(p_encoded.is_ok());
        if let Ok(json) = p_encoded {
            let decoded: Result<AgentPresence, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(presence));

            if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("unknown_key".to_owned(), serde_json::Value::Null);
                }
                let bad: Result<AgentPresence, _> = serde_json::from_value(val);
                prop_assert!(bad.is_err());
            }
        }
    }

    #[test]
    fn factory_discreetness_uncertified_used_caps_always_fails_closed(
        partial in any::<bool>(),
        entry in ident_strategy(),
    ) {
        let used_res = UsedCaps::new(
            BTreeSet::new(),
            false,
            BTreeSet::from([entry]),
            partial,
            BTreeSet::new(),
        );
        prop_assert!(used_res.is_ok());
        if let Ok(used) = used_res {
            let declared = BTreeSet::new();
            prop_assert_eq!(
                verify_factory_discreetness(&used, &declared),
                Err(DiscreetnessRefusal::UncertifiedScan)
            );
        }
    }

    #[test]
    fn sense_key_projection_accepts_pure_and_ambient_reads_only(
        pure_caps in prop::collection::btree_set(ident_strategy(), 0..=5),
        ambient_caps in prop::collection::btree_set(ident_strategy(), 0..=5),
    ) {
        let ambient_only: BTreeSet<String> = ambient_caps.difference(&pure_caps).cloned().collect();
        let impurities: BTreeMap<String, ImpurityKind> = ambient_only
            .iter()
            .map(|c| (c.clone(), ImpurityKind::AmbientRead))
            .collect();
        let partition = PurityPartition {
            used_pure: pure_caps.clone(),
            used_impure: ambient_only.clone(),
            impurities,
            certified: true,
            certified_pure: ambient_only.is_empty(),
            derived_level: PurityLevel::L1Pure,
        };
        let proj = sense_key_projection(&partition);
        prop_assert!(proj.is_ok());
        if let Ok(sk) = proj {
            let expected: BTreeSet<String> = pure_caps.union(&ambient_only).cloned().collect();
            prop_assert_eq!(sk.read_only, expected);
        }
    }

    #[test]
    fn sense_key_projection_refuses_non_ambient_and_unclassified_impurities(
        pure_caps in prop::collection::btree_set(ident_strategy(), 0..=4),
        bad_cap in ident_strategy(),
        bad_kind in non_ambient_impurity_strategy(),
    ) {
        let mut impurities = BTreeMap::new();
        impurities.insert(bad_cap.clone(), bad_kind);
        let partition = PurityPartition {
            used_pure: pure_caps.clone(),
            used_impure: BTreeSet::from([bad_cap.clone()]),
            impurities,
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        prop_assert_eq!(
            sense_key_projection(&partition),
            Err(SenseKeyRefusal {
                capability: bad_cap.clone(),
                kind: bad_kind,
            })
        );

        // Unclassified entry in used_impure (missing from impurities map) fails closed as Unknown.
        let unclassified = PurityPartition {
            used_pure: pure_caps,
            used_impure: BTreeSet::from([bad_cap.clone()]),
            impurities: BTreeMap::new(),
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        prop_assert_eq!(
            sense_key_projection(&unclassified),
            Err(SenseKeyRefusal {
                capability: bad_cap,
                kind: ImpurityKind::Unknown,
            })
        );
    }
}
