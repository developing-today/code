//! Property-based integration tests for `id_worlds::instance_pool::scaling`
//! and `id_worlds::attachment_dispatch` (`Refs #20785`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator,
    LanGameRegistration, ParticipantRole, PoolError, RouteTarget, ScaleDecision,
};
use id_worlds::world::ReplicaFreshness;
use proptest::prelude::*;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn registration(
    app_id: &str,
    max_players: u32,
    supports_spectators: bool,
    default_persistence: InstancePersistenceClass,
) -> LanGameRegistration {
    LanGameRegistration {
        app_id: app_id.to_owned(),
        title: format!("App {app_id}"),
        max_players,
        supports_spectators,
        default_persistence,
        requires_cross_world_write: false,
    }
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Local spawning must never exceed `max_local_instances_per_app`, must
    /// assign strictly unique IDs, and restoring any live instance ID must
    /// fail closed with `PoolError::DuplicateInstanceId`.
    #[test]
    fn prop_spawn_cap_and_duplicate_restore_fail_closed(
        app_id in arb_slug(),
        cap in 1usize..=6usize,
        now_ms in 1_000u64..10_000_000u64,
    ) {
        let cfg = InstancePoolConfig {
            max_local_instances_per_app: cap,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(registration(
            &app_id,
            4,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let mut seen = BTreeSet::new();
        let mut first_desc = None;
        for idx in 0..cap {
            let spawned = match pool.spawn_local_instance(
                &app_id,
                None,
                HostingShape::CommunityHub,
                None,
                now_ms.saturating_add(u64::try_from(idx).unwrap_or(0)),
            ) {
                Ok(desc) => desc,
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "spawn {idx} within cap {cap} failed unexpectedly: {err}"
                    )));
                }
            };
            prop_assert!(seen.insert(spawned.instance_id.clone()));
            if first_desc.is_none() {
                first_desc = Some(spawned);
            }
        }

        prop_assert_eq!(pool.instances_for_app(&app_id).len(), cap);
        let overflow = pool.spawn_local_instance(
            &app_id,
            None,
            HostingShape::CommunityHub,
            None,
            now_ms.saturating_add(100),
        );
        prop_assert_eq!(
            overflow,
            Err(PoolError::PoolSaturated {
                app_id: app_id.clone(),
            })
        );

        if let Some(existing) = first_desc {
            let dup_id = existing.instance_id.clone();
            let dup = pool.restore_instance(existing);
            prop_assert_eq!(dup, Err(PoolError::DuplicateInstanceId(dup_id)));
        }
    }

    /// `PinnedPermanent` instances are never evicted by `drain_idle` or
    /// `drain_instance`; `AutoSaved` instances always emit a matching
    /// `DrainCheckpointHook`; `Ephemeral` instances emit `None`.
    #[test]
    fn prop_drain_protects_pinned_and_emits_autosaved_checkpoint_hook(
        app_id in arb_slug(),
        pin_id in arb_slug(),
        last_seq in 0u64..100_000u64,
        graph_head in any::<[u8; 32]>(),
        spawn_ms in 1_000u64..500_000u64,
        idle_window_ms in 100u64..50_000u64,
    ) {
        let cfg = InstancePoolConfig {
            max_local_instances_per_app: 8,
            idle_drain_after_ms: idle_window_ms,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(registration(
            &app_id,
            4,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let pinned = match pool.spawn_local_instance(
            &app_id,
            None,
            HostingShape::HostedBackstop,
            Some(InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: pin_id,
                lease_id: None,
            }),
            spawn_ms,
        ) {
            Ok(desc) => desc,
            Err(err) => return Err(TestCaseError::fail(format!("spawn pinned failed: {err}"))),
        };
        let autosaved = match pool.spawn_local_instance(
            &app_id,
            None,
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: 60,
            }),
            spawn_ms,
        ) {
            Ok(desc) => desc,
            Err(err) => return Err(TestCaseError::fail(format!("spawn autosaved failed: {err}"))),
        };
        let ephemeral = match pool.spawn_local_instance(
            &app_id,
            None,
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::Ephemeral),
            spawn_ms,
        ) {
            Ok(desc) => desc,
            Err(err) => return Err(TestCaseError::fail(format!("spawn ephemeral failed: {err}"))),
        };

        let update_res = pool.update_instance_load(
            &autosaved.instance_id,
            0,
            0,
            last_seq,
            graph_head,
            spawn_ms,
        );
        prop_assert!(update_res.is_ok());

        let drain_now = spawn_ms.saturating_add(idle_window_ms);
        let decisions = pool.evaluate_scaling(&app_id, last_seq, 1_700_000_000, drain_now);
        prop_assert!(!decisions.iter().any(|d| matches!(
            d,
            ScaleDecision::DrainIdle { instance_id, .. } if instance_id == &pinned.instance_id
        )), "expected ScaleDecision::DrainIdle");

        let drained = pool.drain_idle(drain_now);
        prop_assert!(pool.instance(&pinned.instance_id).is_some());
        prop_assert!(pool.instance(&autosaved.instance_id).is_none());
        prop_assert!(pool.instance(&ephemeral.instance_id).is_none());

        let auto_entry = drained.iter().find(|(id, _)| id == &autosaved.instance_id);
        let eph_entry = drained.iter().find(|(id, _)| id == &ephemeral.instance_id);
        prop_assert!(auto_entry.is_some());
        prop_assert!(eph_entry.is_some());

        if let Some((_, Some(hook))) = auto_entry {
            prop_assert_eq!(&hook.instance_id, &autosaved.instance_id);
            prop_assert_eq!(&hook.world_name, &autosaved.world_id);
            prop_assert_eq!(hook.last_sequence, last_seq);
            prop_assert_eq!(hook.graph_head, graph_head);
        } else {
            return Err(TestCaseError::fail(
                "AutoSaved drain must emit Some(DrainCheckpointHook)",
            ));
        }
        if let Some((_, hook)) = eph_entry {
            prop_assert!(hook.is_none());
        }

        let explicit = pool.drain_instance(&pinned.instance_id);
        prop_assert_eq!(
            explicit,
            Err(PoolError::PinnedPermanentProtected(pinned.instance_id))
        );
    }

    /// Spectator routing must offload to fresh read replicas within lag bound,
    /// reject diverged/ahead or overly stale replicas back to local instances,
    /// and fail closed when `supports_spectators == false`.
    #[test]
    fn prop_spectator_replica_freshness_and_opt_out_bounds(
        app_id in arb_slug(),
        primary_seq in 20u64..10_000u64,
        max_lag in 0u64..16u64,
        lag_delta in 0u64..32u64,
        ahead_delta in 1u64..16u64,
    ) {
        let cfg = InstancePoolConfig {
            max_replica_lag_sequences: max_lag,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(registration(
            &app_id,
            4,
            true,
            InstancePersistenceClass::Ephemeral,
        ));
        let inst = match pool.spawn_local_instance(
            &app_id,
            None,
            HostingShape::CommunityHub,
            None,
            1_000,
        ) {
            Ok(desc) => desc,
            Err(err) => return Err(TestCaseError::fail(format!("spawn failed: {err}"))),
        };
        prop_assert!(pool
            .update_instance_load(&inst.instance_id, 1, 0, primary_seq, [0u8; 32], 1_000)
            .is_ok());

        // 1. Diverged/ahead replica must fail closed and route locally.
        prop_assert!(pool
            .attach_replica(
                &inst.instance_id,
                "replica-ahead",
                ReplicaFreshness {
                    verified_through_sequence: primary_seq.saturating_add(ahead_delta),
                },
            )
            .is_ok(), "expected replica registration to succeed");
        let ahead_route = pool.route_participant(
            &app_id,
            ParticipantRole::Spectator,
            primary_seq,
            1_700_000_000,
            1_010,
        );
        prop_assert!(matches!(ahead_route, Ok(RouteTarget::LocalInstance { .. })), "expected RouteTarget::LocalInstance");

        // 2. Lagging replica routes to ReadReplica iff lag <= max_lag.
        let replica_seq = primary_seq.saturating_sub(lag_delta);
        prop_assert!(pool
            .attach_replica(
                &inst.instance_id,
                "replica-lag",
                ReplicaFreshness {
                    verified_through_sequence: replica_seq,
                },
            )
            .is_ok(), "expected replica registration to succeed");
        let lag_route = pool.route_participant(
            &app_id,
            ParticipantRole::Spectator,
            primary_seq,
            1_700_000_000,
            1_020,
        );
        let actual_lag = primary_seq.saturating_sub(replica_seq);
        if actual_lag <= max_lag {
            prop_assert!(matches!(
                lag_route,
                Ok(RouteTarget::ReadReplica { ref replica_host, .. }) if replica_host == "replica-lag"
            ), "expected RouteTarget::ReadReplica");
        } else {
            prop_assert!(matches!(lag_route, Ok(RouteTarget::LocalInstance { .. })), "expected RouteTarget::LocalInstance");
        }

        // 3. App with spectators disabled must fail closed.
        let no_spec_app = format!("{app_id}-nospec");
        pool.register_game(registration(
            &no_spec_app,
            4,
            false,
            InstancePersistenceClass::Ephemeral,
        ));
        let refused = pool.route_participant(
            &no_spec_app,
            ParticipantRole::Spectator,
            primary_seq,
            1_700_000_000,
            1_030,
        );
        prop_assert_eq!(refused, Err(PoolError::SpectatorsNotSupported(no_spec_app)));
    }

    /// `AttachmentDispatch` must enforce tick-boundary staging, preserve
    /// in-flight cloned snapshots across later detaches, and fail closed on
    /// capability-ceiling violations.
    #[test]
    fn prop_attachment_dispatch_tick_isolation_and_ceiling_refusal(
        entity_id in arb_slug(),
        library_id in arb_slug(),
        major in 1u64..10u64,
        minor in 0u64..20u64,
        patch in 0u64..20u64,
    ) {
        let version_str = format!("{major}.{minor}.{patch}");
        let version = match LibraryVersion::parse(&version_str) {
            Ok(ver) => ver,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "version {version_str} should parse: {err:?}"
                )));
            }
        };

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("genre".to_owned(), cap_set(&["author-a"]));
        let mut dispatch = AttachmentDispatch::new(
            cap_set(&["chat.say", "records.read"]),
            attach_capable,
        );
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: cap_set(&["chat.say", "records.read", "records.write"]),
        });

        // Ceiling-exceeding offer is refused and never resolves after begin_tick.
        let refused_offer = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: cap_set(&["records.write"]),
            declares_migration: false,
        };
        prop_assert!(dispatch.attach("owner-1", &entity_id, refused_offer).is_err());
        dispatch.begin_tick();
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );

        // Valid staged attach stays invisible until begin_tick.
        let valid_offer = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: cap_set(&["chat.say"]),
            declares_migration: false,
        };
        prop_assert!(dispatch.attach("owner-1", &entity_id, valid_offer).is_ok());
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );

        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        match dispatch.resolve_invocation(&entity_id, &library_id) {
            Ok(active) => prop_assert_eq!(&active.version, &version),
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "expected resolved attachment after begin_tick: {err}"
                )));
            }
        }

        // Cloned in-flight snapshot remains attached after detach + begin_tick.
        let in_flight = dispatch.snapshot().clone();
        prop_assert!(dispatch.detach("owner-1", &entity_id, &library_id).is_ok());
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        dispatch.begin_tick();
        prop_assert!(in_flight.is_attached(&entity_id, &library_id));
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id,
                library_id,
            })
        );
    }
}
