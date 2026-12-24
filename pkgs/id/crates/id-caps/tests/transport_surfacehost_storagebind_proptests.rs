//! Property-based tests for `transport_suitability`, `surface_host`, and `storage_binding`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::role_config::RoleRegistry;
use id_caps::storage_binding::{
    BindingOutcome, Shortfall, StoragePlane, StorageStore, StoreBackend, StoreDurability,
    bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::{NeedKind, NeedSpec, SharedScope, StorageNeed, StorageNeeds};
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceId,
    WorkSurfaces,
};
use proptest::prelude::*;

fn latency_from_idx(idx: u8) -> LatencyClass {
    match idx % 4 {
        0 => LatencyClass::Realtime,
        1 => LatencyClass::Interactive,
        2 => LatencyClass::TurnBased,
        _ => LatencyClass::Async,
    }
}

fn carrier_from_idx(idx: u8) -> DeliveryCarrier {
    match idx % 4 {
        0 => DeliveryCarrier::Poll,
        1 => DeliveryCarrier::Sse,
        2 => DeliveryCarrier::WebSocket,
        _ => DeliveryCarrier::Quic,
    }
}

proptest! {
    #[test]
    fn transport_suitability_validation_and_preflight_rules(
        lat_idx in 0_u8..4,
        carrier_idx in 0_u8..4,
        tick_hz in 1_u32..=MAX_TICK_HZ,
        comfort_rtt in 1_u32..=MAX_COMFORTABLE_RTT_MS,
        client_rtt in 1_u32..=70_000,
        poll_ms in 1_u32..=2_000,
        min_tier in 0_u8..=MAX_CARRIER_TIER,
        client_tier in 0_u8..=MAX_CARRIER_TIER,
        supports_asym in any::<bool>(),
    ) {
        // BEST_FIRST is strictly descending.
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            prop_assert!(pair[0] > pair[1]);
        }

        let lat = latency_from_idx(lat_idx);
        let carrier = carrier_from_idx(carrier_idx);
        let declared = TransportSuitability {
            latency_class: lat,
            // Production validation: an async app declares no target_tick_hz.
            target_tick_hz: if lat == LatencyClass::Async { None } else { Some(tick_hz) },
            max_comfortable_rtt_ms: Some(comfort_rtt),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: supports_asym,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(declared.validate().is_ok());

        // Invalid bounds fail validation.
        let mut bad_tier = declared.clone();
        bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(bad_tier.validate().is_err());

        let mut bad_tick = declared.clone();
        bad_tick.target_tick_hz = Some(0);
        prop_assert!(bad_tick.validate().is_err());

        let client = ClientTransport {
            carrier,
            poll_interval_ms: Some(poll_ms),
            rtt_ms: Some(client_rtt),
            carrier_tier: Some(client_tier),
        };
        let pf = transport_preflight(&declared, &client);
        let has = |k: TransportWarningKind| pf.warnings.iter().any(|w| w.kind == k);

        prop_assert_eq!(has(TransportWarningKind::PollingLatency), !carrier.pushes() && lat.needs_push());
        // An async declaration carries no tick, so the poll-vs-tick
        // comparison uses an effective tick of 0 there.
        let effective_tick = if lat == LatencyClass::Async { 0 } else { tick_hz };
        prop_assert_eq!(
            has(TransportWarningKind::PollSlowerThanTick),
            !carrier.pushes() && u64::from(poll_ms) * u64::from(effective_tick) > 1000
        );
        prop_assert_eq!(
            has(TransportWarningKind::AsymmetricCarrier),
            carrier == DeliveryCarrier::Sse && lat.needs_push() && !supports_asym
        );
        prop_assert_eq!(has(TransportWarningKind::RttAboveComfort), client_rtt > comfort_rtt);
        prop_assert_eq!(has(TransportWarningKind::BelowMinTier), client_tier < min_tier);
        prop_assert_eq!(pf.blocks(), client_tier < min_tier);
    }

    #[test]
    fn surface_host_serializes_edits_retries_and_abandon(
        text_a in "[a-z0-9]{1,16}",
        text_b in "[a-z0-9]{1,16}",
        abandon in any::<bool>(),
    ) {
        let mut ws = WorkSurfaces::new("world-host");
        let registry = RoleRegistry::new("world-host");
        let owner = SurfaceActor::owner("owner-1");
        let def = DocumentDefinition {
            name: "doc".to_owned(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::from([(
                "editor".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        prop_assert!(ws.define_document(&owner, def, 1).is_ok());

        let host = SurfaceHost::new(ws);
        prop_assert!(host.serializes());

        // Direct write advances revision to 1.
        let sid = SurfaceId::Document("doc".to_owned());
        let w = host.write(&owner, &sid, 2, |s| {
            s.edit_document(&registry, &owner, "doc", EditOp::Append { text: text_a.clone() }, 0, 2)
        });
        prop_assert_eq!(w, Ok(1));

        // edit_with_retry either lands at revision 2 or abandons cleanly with 0 rejections.
        let outcome = host.edit_with_retry(&registry, &owner, "doc", 3, 3, |_view, _stale| {
            if abandon {
                None
            } else {
                Some(EditOp::Append { text: text_b.clone() })
            }
        });
        if abandon {
            prop_assert_eq!(outcome, Ok(RetryOutcome::Abandoned { rejections: 0 }));
        } else {
            prop_assert_eq!(
                outcome,
                Ok(RetryOutcome::Edited {
                    revision: 2,
                    rejections: 0,
                })
            );
        }

        let recovered = host.into_surfaces();
        prop_assert_eq!(recovered.world(), "world-host");
    }

    #[test]
    fn storage_binding_parsers_capacity_and_durability_floors(
        backend_idx in 0_usize..StoreBackend::ALL.len(),
        dur_idx in 0_usize..StoreDurability::ALL.len(),
        need_bytes in 1_u64..10_000,
        cap_bytes in 1_u64..10_000,
        unknown in "bad_store_[a-z]{3,8}",
    ) {
        let backend = StoreBackend::ALL[backend_idx];
        let dur = StoreDurability::ALL[dur_idx];
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreBackend::parse(&unknown), None);
        prop_assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
        prop_assert_eq!(StoreDurability::parse(&unknown), None);

        // Plane TOML rejects binding to an undeclared store.
        let bad_toml = format!("[storage.stores]\n[storage.bindings]\nstate = \"{unknown}\"\n");
        prop_assert!(storage_plane_from_toml(&bad_toml).is_err());

        // Binding a required KvScoped need against a store checks durability floor (>= SyncLocal) and capacity.
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            "kv_main".to_owned(),
            StorageNeed {
                required: true,
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::WorldUser,
                    max_bytes: need_bytes,
                    atomic_batch: false,
                },
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let mut stores = BTreeMap::new();
        stores.insert(
            "primary".to_owned(),
            StorageStore {
                backend,
                kinds: BTreeSet::from([NeedKind::KvScoped]),
                max_bytes: Some(cap_bytes),
                durability: dur,
                range_read: false,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let plane = StoragePlane {
            stores,
            bindings: BTreeMap::from([
                ("kv_main".to_owned(), "primary".to_owned()),
                ("orphan_need".to_owned(), "primary".to_owned()),
            ]),
        };

        let report = bind_storage_needs(&needs, &plane);
        prop_assert_eq!(report.orphan_bindings.clone(), vec!["orphan_need".to_owned()]);

        let durability_ok = dur >= StoreDurability::SyncLocal;
        let capacity_ok = need_bytes <= cap_bytes;
        if durability_ok && capacity_ok {
            prop_assert!(report.is_launch_ready(&needs));
            prop_assert_eq!(report.bound_store("kv_main"), Some("primary"));
            prop_assert_eq!(report.shortfall_count(), 0);
        } else {
            prop_assert!(!report.is_launch_ready(&needs));
            prop_assert_eq!(report.shortfall_count(), 1);
            if !durability_ok {
                prop_assert!(matches!(
                    report.outcomes.get("kv_main"),
                    Some(BindingOutcome::Shortfall(list))
                        if list.iter().any(|s| matches!(s, Shortfall::DurabilityBelowNeed { .. }))
                ), "expected Some");
            } else {
                prop_assert!(matches!(
                    report.outcomes.get("kv_main"),
                    Some(BindingOutcome::Shortfall(list))
                        if list.iter().any(|s| matches!(s, Shortfall::CapacityExceeded { .. }))
                ), "expected Some");
            }
        }
    }
}
