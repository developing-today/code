//! Property-based tests for `id_worlds::instance_pool` hosting shapes,
//! graduation invariants, persistence classes, and descriptor metrics
//! (`src/instance_pool/mod.rs`, Refs #20785).

use std::collections::BTreeSet;
use std::str::FromStr;

use id_worlds::instance_pool::{
    DrainCheckpointHook, GameInstanceDescriptor, GraduationError, GraduationSnapshot, HostingShape,
    InstancePersistenceClass, InstancePoolConfig, LanGameRegistration, ShapeObligations,
    verify_graduation_invariants,
};
use proptest::prelude::*;

fn arb_shape() -> impl Strategy<Value = HostingShape> {
    prop_oneof![
        Just(HostingShape::SoloLan),
        Just(HostingShape::FriendTicket),
        Just(HostingShape::CommunityHub),
        Just(HostingShape::HostedBackstop),
    ]
}

fn arb_non_empty_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._:/-]{0,24}".prop_map(String::from)
}

fn arb_whitespace() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof![Just(' '), Just('\t'), Just('\n')], 0..=6)
        .prop_map(|chars| chars.into_iter().collect())
}

fn arb_caps() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[a-z][a-z0-9._-]{0,16}", 0..=8)
}

fn arb_persistence() -> impl Strategy<Value = InstancePersistenceClass> {
    prop_oneof![
        Just(InstancePersistenceClass::Ephemeral),
        any::<u64>().prop_map(
            |checkpoint_interval_secs| InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs,
            }
        ),
        (arb_non_empty_id(), prop::option::of(arb_non_empty_id())).prop_map(
            |(gc_pin_id, lease_id)| InstancePersistenceClass::PinnedPermanent {
                gc_pin_id,
                lease_id,
            }
        ),
    ]
}

fn make_descriptor(
    active_players: u32,
    max_players: u32,
    active_spectators: u32,
    last_activity_ms: u64,
    replica_verified_through_sequence: Option<u64>,
    shape: HostingShape,
    persistence: InstancePersistenceClass,
) -> GameInstanceDescriptor {
    GameInstanceDescriptor {
        instance_id: "inst-1".to_owned(),
        world_id: "world-1".to_owned(),
        app_id: "chess".to_owned(),
        title: "Chess".to_owned(),
        host_node: "node-a".to_owned(),
        hosting_shape: shape,
        persistence,
        active_players,
        max_players,
        active_spectators,
        last_sequence: 42,
        graph_head: [7u8; 32],
        last_activity_ms,
        replica_host: replica_verified_through_sequence.map(|_| "replica-1".to_owned()),
        replica_verified_through_sequence,
        draining: false,
    }
}

proptest! {
    #[test]
    fn hosting_shape_string_and_serde_roundtrip(shape in arb_shape()) {
        let canonical = shape.as_str();
        prop_assert_eq!(HostingShape::from_str(canonical), Ok(shape));

        let hyphenated = canonical.replace('_', "-");
        prop_assert_eq!(HostingShape::from_str(&hyphenated), Ok(shape));

        let padded_upper = format!("  {} \t", canonical.to_ascii_uppercase());
        prop_assert_eq!(HostingShape::from_str(&padded_upper), Ok(shape));

        let json = match serde_json::to_string(&shape) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: HostingShape = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, shape);
    }

    #[test]
    fn hosting_shape_from_str_rejects_unknown_tokens(bad in "[0-9][a-z0-9_]{1,16}") {
        prop_assert!(HostingShape::from_str(&bad).is_err());
    }

    #[test]
    fn hosting_shape_obligations_satisfy_contract_and_serde_roundtrip(shape in arb_shape()) {
        let ob = shape.obligations();
        prop_assert_eq!(ob.shape, shape);
        prop_assert!(ob.allows_custom_encrypted_relay);
        prop_assert!(ob.preserves_world_id_on_graduation);
        prop_assert_eq!(ob.requires_endpoint_ticket, shape != HostingShape::SoloLan);
        prop_assert_eq!(ob.supports_multi_instance_pool, shape >= HostingShape::CommunityHub);
        prop_assert_eq!(ob.requires_central_hosted_custody, shape == HostingShape::HostedBackstop);

        let json = match serde_json::to_string(&ob) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: ShapeObligations = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, ob);
    }

    #[test]
    fn verify_graduation_invariants_accepts_identical_world_across_any_shapes(
        world_id in arb_non_empty_id(),
        journal_schema in arb_non_empty_id(),
        capabilities in arb_caps(),
        shape_before in arb_shape(),
        shape_after in arb_shape(),
    ) {
        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: capabilities.clone(),
            shape: shape_before,
        };
        let after = GraduationSnapshot {
            world_id,
            journal_schema,
            capabilities,
            shape: shape_after,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after), Ok(()));
    }

    #[test]
    fn verify_graduation_invariants_rejects_empty_and_drifted_fields(
        world_id in arb_non_empty_id(),
        other_world_id in arb_non_empty_id(),
        journal_schema in arb_non_empty_id(),
        other_schema in arb_non_empty_id(),
        ws in arb_whitespace(),
        capabilities in arb_caps(),
        extra_cap in "[a-z][a-z0-9._-]{0,16}",
        shape_before in arb_shape(),
        shape_after in arb_shape(),
    ) {
        prop_assume!(world_id != other_world_id);
        prop_assume!(journal_schema != other_schema);
        prop_assume!(!capabilities.contains(&extra_cap));

        let base = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: capabilities.clone(),
            shape: shape_before,
        };

        let mut empty_world = base.clone();
        empty_world.world_id = ws.clone();
        prop_assert_eq!(
            verify_graduation_invariants(&empty_world, &base),
            Err(GraduationError::EmptyField { field: "world_id" })
        );

        let mut empty_schema = base.clone();
        empty_schema.journal_schema = ws;
        prop_assert_eq!(
            verify_graduation_invariants(&base, &empty_schema),
            Err(GraduationError::EmptyField { field: "journal_schema" })
        );

        let changed_world = GraduationSnapshot {
            world_id: other_world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: capabilities.clone(),
            shape: shape_after,
        };
        prop_assert_eq!(
            verify_graduation_invariants(&base, &changed_world),
            Err(GraduationError::WorldIdChanged {
                before: world_id,
                after: other_world_id,
            })
        );

        let changed_schema = GraduationSnapshot {
            world_id: base.world_id.clone(),
            journal_schema: other_schema.clone(),
            capabilities: capabilities.clone(),
            shape: shape_after,
        };
        prop_assert_eq!(
            verify_graduation_invariants(&base, &changed_schema),
            Err(GraduationError::JournalSchemaChanged {
                before: journal_schema,
                after: other_schema,
            })
        );

        let mut changed_caps = capabilities;
        changed_caps.insert(extra_cap);
        let drifted = GraduationSnapshot {
            world_id: base.world_id.clone(),
            journal_schema: base.journal_schema.clone(),
            capabilities: changed_caps,
            shape: shape_after,
        };
        prop_assert_eq!(
            verify_graduation_invariants(&base, &drifted),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    #[test]
    fn persistence_class_predicates_and_serde_roundtrip(persistence in arb_persistence()) {
        match &persistence {
            InstancePersistenceClass::Ephemeral => {
                prop_assert!(!persistence.is_pinned_permanent());
                prop_assert_eq!(persistence.kind_str(), "ephemeral");
            }
            InstancePersistenceClass::AutoSaved { .. } => {
                prop_assert!(!persistence.is_pinned_permanent());
                prop_assert_eq!(persistence.kind_str(), "auto_saved");
            }
            InstancePersistenceClass::PinnedPermanent { .. } => {
                prop_assert!(persistence.is_pinned_permanent());
                prop_assert_eq!(persistence.kind_str(), "pinned_permanent");
            }
        }

        let json = match serde_json::to_string(&persistence) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: InstancePersistenceClass = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, persistence);
    }

    #[test]
    fn descriptor_utilization_idle_drain_and_replica_freshness_invariants(
        max_players in 0u32..=1000u32,
        active_players in 0u32..=1000u32,
        active_spectators in 0u32..=100u32,
        last_activity_ms in 0u64..=1_000_000u64,
        now_ms in 0u64..=1_000_000u64,
        idle_drain_after_ms in 1u64..=500_000u64,
        verified_seq in prop::option::of(any::<u64>()),
        shape in arb_shape(),
        persistence in arb_persistence(),
    ) {
        let desc = make_descriptor(
            active_players,
            max_players,
            active_spectators,
            last_activity_ms,
            verified_seq,
            shape,
            persistence,
        );

        let util = desc.utilization_permille();
        if max_players == 0 {
            prop_assert_eq!(util, 1000);
        } else {
            let expected = u32::try_from(
                u64::from(active_players) * 1000 / u64::from(max_players),
            )
            .unwrap_or(u32::MAX);
            prop_assert_eq!(util, expected);
            if active_players <= max_players {
                prop_assert!(util <= 1000);
            }
        }

        let idle = desc.is_idle_for_drain(now_ms, idle_drain_after_ms);
        let expected_idle = active_players == 0
            && active_spectators == 0
            && now_ms.saturating_sub(last_activity_ms) >= idle_drain_after_ms;
        prop_assert_eq!(idle, expected_idle);

        let freshness = desc.replica_freshness();
        prop_assert_eq!(
            freshness.map(|f| f.verified_through_sequence),
            verified_seq
        );

        let json = match serde_json::to_string(&desc) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("descriptor serialize failed: {err}"))),
        };
        let decoded: GameInstanceDescriptor = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("descriptor deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, desc);
    }

    #[test]
    fn registration_hook_and_config_serde_roundtrip(
        app_id in arb_non_empty_id(),
        title in arb_non_empty_id(),
        max_players in 1u32..=256u32,
        supports_spectators in any::<bool>(),
        requires_cross_world_write in any::<bool>(),
        persistence in arb_persistence(),
        last_sequence in any::<u64>(),
        graph_head in prop::array::uniform32(any::<u8>()),
        max_local in 1usize..=64usize,
        scale_out in 100u32..=1000u32,
        idle_ms in 1_000u64..=600_000u64,
    ) {
        let reg = LanGameRegistration {
            app_id: app_id.clone(),
            title,
            max_players,
            supports_spectators,
            default_persistence: persistence,
            requires_cross_world_write,
        };
        let reg_json = match serde_json::to_string(&reg) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("reg serialize failed: {err}"))),
        };
        let reg_back: LanGameRegistration = match serde_json::from_str(&reg_json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("reg deserialize failed: {err}"))),
        };
        prop_assert_eq!(reg_back, reg);

        let hook = DrainCheckpointHook {
            world_name: app_id,
            instance_id: "inst-hook".to_owned(),
            last_sequence,
            graph_head,
        };
        let hook_json = match serde_json::to_string(&hook) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("hook serialize failed: {err}"))),
        };
        let hook_back: DrainCheckpointHook = match serde_json::from_str(&hook_json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("hook deserialize failed: {err}"))),
        };
        prop_assert_eq!(hook_back, hook);

        let cfg = InstancePoolConfig {
            max_local_instances_per_app: max_local,
            scale_out_utilization_permille: scale_out,
            idle_drain_after_ms: idle_ms,
            ..InstancePoolConfig::default()
        };
        let cfg_json = match serde_json::to_string(&cfg) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("cfg serialize failed: {err}"))),
        };
        let cfg_back: InstancePoolConfig = match serde_json::from_str(&cfg_json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("cfg deserialize failed: {err}"))),
        };
        prop_assert_eq!(cfg_back, cfg);
    }
}
