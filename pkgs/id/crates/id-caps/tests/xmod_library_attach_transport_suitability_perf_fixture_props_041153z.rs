#![forbid(unsafe_code)]
#![allow(missing_docs)]

//! Cross-module property-based tests for `id_caps::library_attach`,
//! `id_caps::transport_suitability`, and `id_caps::platform_performance_fixture`.
//!
//! Producer batch Run 93 (`041153z`, Refs #20785, Refs #4403).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, DetachRefusal, EntityRecord, InertReason, LibraryOffer,
    LibraryVersion, StateDecisionRefusal, VersionParseError,
};
use id_caps::platform_performance_fixture::{EcsWorkloadFixture, PerformanceFixtureError};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use proptest::prelude::*;

const CAP_UNIVERSE: [&str; 6] = [
    "cap.read",
    "cap.write",
    "cap.net",
    "cap.timer",
    "cap.storage",
    "cap.audio",
];

fn cap_subset_from_mask(mask: u8) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for (idx, name) in CAP_UNIVERSE.iter().enumerate() {
        if (mask & (1_u8 << idx)) != 0 {
            set.insert((*name).to_owned());
        }
    }
    set
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

fn carrier_list_from_mask(mask: u8) -> Vec<DeliveryCarrier> {
    let mut out = Vec::new();
    for (idx, carrier) in DeliveryCarrier::BEST_FIRST.iter().enumerate() {
        if (mask & (1_u8 << idx)) != 0 {
            out.push(*carrier);
        }
    }
    out
}

fn arb_valid_transport_suitability() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        proptest::option::of(1_u32..=MAX_TICK_HZ),
        proptest::option::of(1_u32..=MAX_COMFORTABLE_RTT_MS),
        proptest::option::of(0_u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        0_u8..16_u8,
        0_u8..16_u8,
        proptest::option::of("[a-zA-Z0-9 .,_-]{1,40}"),
    )
        .prop_map(
            |(
                latency_class,
                raw_tick,
                max_comfortable_rtt_ms,
                min_carrier_tier,
                supports_asymmetric,
                pref_mask,
                deg_mask,
                degraded_warning,
            )| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    raw_tick
                };
                // Keep preferred and degraded strictly disjoint for valid declarations.
                let disjoint_deg_mask = deg_mask & !pref_mask;
                let sanitized_warning = degraded_warning.and_then(|w| {
                    if w.trim().is_empty() {
                        None
                    } else {
                        Some(w)
                    }
                });
                TransportSuitability {
                    latency_class,
                    target_tick_hz,
                    max_comfortable_rtt_ms,
                    min_carrier_tier,
                    supports_asymmetric,
                    preferred_carriers: carrier_list_from_mask(pref_mask),
                    degraded_carriers: carrier_list_from_mask(disjoint_deg_mask),
                    degraded_warning: sanitized_warning,
                }
            },
        )
}

fn arb_client_transport() -> impl Strategy<Value = ClientTransport> {
    (
        arb_carrier(),
        proptest::option::of(0_u32..=10_000_u32),
        proptest::option::of(0_u32..=120_000_u32),
        proptest::option::of(0_u8..=MAX_CARRIER_TIER),
    )
        .prop_map(|(carrier, poll_interval_ms, rtt_ms, carrier_tier)| ClientTransport {
            carrier,
            poll_interval_ms,
            rtt_ms,
            carrier_tier,
        })
}

proptest! {
    #[test]
    fn library_version_display_parse_roundtrip_and_strict_order(
        major in any::<u64>(),
        minor in any::<u64>(),
        patch in any::<u64>(),
        extra in 0_u64..1000_u64,
    ) {
        let full = LibraryVersion { major, minor, patch };
        let formatted = format!("{full}");
        prop_assert_eq!(LibraryVersion::parse(&formatted), Ok(full));

        let major_only = format!("{major}");
        prop_assert_eq!(
            LibraryVersion::parse(&major_only),
            Ok(LibraryVersion { major, minor: 0, patch: 0 })
        );

        let major_minor = format!("{major}.{minor}");
        prop_assert_eq!(
            LibraryVersion::parse(&major_minor),
            Ok(LibraryVersion { major, minor, patch: 0 })
        );

        let four_part = format!("{major}.{minor}.{patch}.{extra}");
        prop_assert_eq!(
            LibraryVersion::parse(&four_part),
            Err(VersionParseError { text: four_part })
        );

        let bad_alpha = format!("{major}.v{minor}.{patch}");
        prop_assert_eq!(
            LibraryVersion::parse(&bad_alpha),
            Err(VersionParseError { text: bad_alpha })
        );

        prop_assert_eq!(
            LibraryVersion::parse(""),
            Err(VersionParseError { text: String::new() })
        );
    }

    #[test]
    fn library_attach_never_widens_held_intersection_ceiling(
        held_mask in 0_u8..64_u8,
        ceiling_mask in 0_u8..64_u8,
        req_mask in 0_u8..64_u8,
    ) {
        let held_caps = cap_subset_from_mask(held_mask);
        let ceiling = cap_subset_from_mask(ceiling_mask);
        let requirements = cap_subset_from_mask(req_mask);

        let permitted: BTreeSet<String> = held_caps.intersection(&ceiling).cloned().collect();
        let expected_widening: BTreeSet<String> =
            requirements.difference(&permitted).cloned().collect();

        let mut registry = AttachmentRegistry::new(ceiling, BTreeMap::new());
        registry.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "avatar".to_owned(),
            owner: "alice".to_owned(),
            held_caps,
        });

        let offer = LibraryOffer {
            library_id: "lib-hash-1".to_owned(),
            version: LibraryVersion { major: 1, minor: 0, patch: 0 },
            requirements: requirements.clone(),
            declares_migration: false,
        };

        let result = registry.attach("alice", "ent-1", offer);
        if expected_widening.is_empty() {
            prop_assert_eq!(result, Ok(()));
            let snap = registry.begin_tick();
            prop_assert!(snap.is_attached("ent-1", "lib-hash-1"));
            let active = snap.resolve("ent-1", "lib-hash-1");
            prop_assert!(active.is_some());
            if let Some(att) = active {
                prop_assert_eq!(&att.requirements, &requirements);
            }
        } else {
            prop_assert_eq!(
                result,
                Err(AttachRefusal::CapabilityWidening { widening: expected_widening })
            );
            let snap = registry.begin_tick();
            prop_assert!(!snap.is_attached("ent-1", "lib-hash-1"));
        }
    }

    #[test]
    fn library_attach_authorization_and_snapshot_isolation(
        use_class_author in any::<bool>(),
        major in 1_u64..10_u64,
        minor in 0_u64..10_u64,
    ) {
        let ceiling = cap_subset_from_mask(0b0000_0011);
        let mut attach_capable = BTreeMap::new();
        let mut authors = BTreeSet::new();
        authors.insert("bob".to_owned());
        attach_capable.insert("widget".to_owned(), authors);

        let mut registry = AttachmentRegistry::new(ceiling, attach_capable);
        registry.register_entity(EntityRecord {
            entity_id: "e1".to_owned(),
            class: "widget".to_owned(),
            owner: "alice".to_owned(),
            held_caps: cap_subset_from_mask(0b0000_0011),
        });

        let offer = LibraryOffer {
            library_id: "lib-a".to_owned(),
            version: LibraryVersion { major, minor, patch: 0 },
            requirements: cap_subset_from_mask(0b0000_0001),
            declares_migration: false,
        };

        // Unauthorized actor cannot attach.
        prop_assert_eq!(
            registry.attach("mallory", "e1", offer.clone()),
            Err(AttachRefusal::NotAuthorized { actor: "mallory".to_owned() })
        );

        let actor = if use_class_author { "bob" } else { "alice" };
        prop_assert_eq!(registry.attach(actor, "e1", offer), Ok(()));
        let snap_before = registry.begin_tick();
        prop_assert!(snap_before.is_attached("e1", "lib-a"));

        // Unauthorized actor cannot detach.
        prop_assert_eq!(
            registry.detach("mallory", "e1", "lib-a"),
            Err(DetachRefusal::NotAuthorized { actor: "mallory".to_owned() })
        );

        // Authorized actor stages detach; prior snapshot remains isolated even after begin_tick.
        prop_assert_eq!(registry.detach(actor, "e1", "lib-a"), Ok(()));
        let snap_after = registry.begin_tick();
        prop_assert!(snap_before.is_attached("e1", "lib-a"));
        prop_assert!(!snap_after.is_attached("e1", "lib-a"));
    }

    #[test]
    fn library_attach_state_lifecycle_detach_revive_and_major_park_adopt(
        payload in proptest::collection::vec(any::<u8>(), 1..32),
        declares_migration in any::<bool>(),
    ) {
        let mut registry = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
        registry.register_entity(EntityRecord {
            entity_id: "e1".to_owned(),
            class: "core".to_owned(),
            owner: "owner".to_owned(),
            held_caps: BTreeSet::new(),
        });

        let v1_0 = LibraryOffer {
            library_id: "lib-s".to_owned(),
            version: LibraryVersion { major: 1, minor: 0, patch: 0 },
            requirements: BTreeSet::new(),
            declares_migration: false,
        };
        prop_assert_eq!(registry.attach("owner", "e1", v1_0.clone()), Ok(()));
        let _ = registry.begin_tick();
        prop_assert_eq!(registry.put_state("e1", "lib-s", payload.clone()), Ok(()));
        prop_assert_eq!(registry.get_state("e1", "lib-s"), Some(payload.as_slice()));

        // Detach moves live state to inert(Detached); same-major reattach revives it.
        prop_assert_eq!(registry.detach("owner", "e1", "lib-s"), Ok(()));
        let _ = registry.begin_tick();
        prop_assert_eq!(registry.get_state("e1", "lib-s"), None);
        let detached_inert = registry.inert_entries("e1", "lib-s", 1);
        prop_assert_eq!(detached_inert.len(), 1);
        prop_assert_eq!(detached_inert[0].reason, InertReason::Detached);
        prop_assert!(!detached_inert[0].flagged());

        prop_assert_eq!(registry.attach("owner", "e1", v1_0), Ok(()));
        let _ = registry.begin_tick();
        prop_assert_eq!(registry.get_state("e1", "lib-s"), Some(payload.as_slice()));

        // Minor upgrade: carries over live iff declares_migration; else inert + flagged.
        let v1_1 = LibraryOffer {
            library_id: "lib-s".to_owned(),
            version: LibraryVersion { major: 1, minor: 1, patch: 0 },
            requirements: BTreeSet::new(),
            declares_migration,
        };
        prop_assert_eq!(registry.attach("owner", "e1", v1_1), Ok(()));
        let _ = registry.begin_tick();
        if declares_migration {
            prop_assert_eq!(registry.get_state("e1", "lib-s"), Some(payload.as_slice()));
            // Major upgrade parks live state under v1; non-owner cannot adopt; owner can.
            let v2_0 = LibraryOffer {
                library_id: "lib-s".to_owned(),
                version: LibraryVersion { major: 2, minor: 0, patch: 0 },
                requirements: BTreeSet::new(),
                declares_migration: false,
            };
            prop_assert_eq!(registry.attach("owner", "e1", v2_0), Ok(()));
            let _ = registry.begin_tick();
            prop_assert_eq!(registry.get_state("e1", "lib-s"), None);
            let parked = registry.inert_entries("e1", "lib-s", 1);
            prop_assert_eq!(parked.len(), 1);
            prop_assert_eq!(parked[0].reason, InertReason::MajorParked);
            prop_assert!(!parked[0].flagged());

            prop_assert_eq!(
                registry.adopt_parked("other", "e1", "lib-s", 1),
                Err(StateDecisionRefusal::NotOwner { actor: "other".to_owned() })
            );
            prop_assert_eq!(registry.adopt_parked("owner", "e1", "lib-s", 1), Ok(()));
            prop_assert_eq!(registry.get_state("e1", "lib-s"), Some(payload.as_slice()));
        } else {
            prop_assert_eq!(registry.get_state("e1", "lib-s"), None);
            let inert = registry.inert_entries("e1", "lib-s", 1);
            prop_assert_eq!(inert.len(), 1);
            prop_assert_eq!(inert[0].reason, InertReason::MinorUpgradeNoMigration);
            prop_assert!(inert[0].flagged());
            prop_assert_eq!(
                registry.drop_inert("other", "e1", "lib-s", 1),
                Err(StateDecisionRefusal::NotOwner { actor: "other".to_owned() })
            );
            prop_assert_eq!(registry.drop_inert("owner", "e1", "lib-s", 1), Ok(1));
            prop_assert!(registry.inert_entries("e1", "lib-s", 1).is_empty());
        }
    }

    #[test]
    fn transport_suitability_validate_rejects_out_of_range_and_overlaps(
        valid in arb_valid_transport_suitability(),
        bad_tick in (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 500),
        bad_rtt in (MAX_COMFORTABLE_RTT_MS + 1)..=(MAX_COMFORTABLE_RTT_MS + 5000),
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
        carrier in arb_carrier(),
    ) {
        prop_assert!(valid.validate().is_ok());

        let mut zero_tick = valid.clone();
        zero_tick.target_tick_hz = Some(0);
        prop_assert!(zero_tick.validate().is_err());

        let mut high_tick = valid.clone();
        high_tick.target_tick_hz = Some(bad_tick);
        prop_assert!(high_tick.validate().is_err());

        let mut async_with_tick = valid.clone();
        async_with_tick.latency_class = LatencyClass::Async;
        async_with_tick.target_tick_hz = Some(10);
        prop_assert!(async_with_tick.validate().is_err());

        let mut high_rtt = valid.clone();
        high_rtt.max_comfortable_rtt_ms = Some(bad_rtt);
        prop_assert!(high_rtt.validate().is_err());

        let mut high_tier = valid.clone();
        high_tier.min_carrier_tier = Some(bad_tier);
        prop_assert!(high_tier.validate().is_err());

        let mut overlap = valid.clone();
        overlap.preferred_carriers = vec![carrier];
        overlap.degraded_carriers = vec![carrier];
        prop_assert!(overlap.validate().is_err());

        let mut duplicate = valid.clone();
        duplicate.preferred_carriers = vec![carrier, carrier];
        duplicate.degraded_carriers.clear();
        prop_assert!(duplicate.validate().is_err());

        let mut ctrl_warning = valid.clone();
        ctrl_warning.degraded_warning = Some("line1\nline2".to_owned());
        prop_assert!(ctrl_warning.validate().is_err());

        let mut long_warning = valid;
        long_warning.degraded_warning = Some("a".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(long_warning.validate().is_err());
    }

    #[test]
    fn transport_preflight_blocks_iff_below_min_tier_and_warnings_ordered(
        declared in arb_valid_transport_suitability(),
        client in arb_client_transport(),
    ) {
        let preflight = transport_preflight(&declared, &client);

        let expected_block = match (client.carrier_tier, declared.min_carrier_tier) {
            (Some(tier), Some(min_tier)) => tier < min_tier,
            _ => false,
        };
        prop_assert_eq!(preflight.blocks(), expected_block);

        for pair in preflight.warnings.windows(2) {
            prop_assert!(pair[0].kind < pair[1].kind);
        }
        for warning in &preflight.warnings {
            prop_assert_eq!(warning.blocking, warning.kind == TransportWarningKind::BelowMinTier);
            prop_assert!(!warning.message.trim().is_empty());
        }
    }

    #[test]
    fn transport_preflight_upgrade_hints_strictly_better_push_non_degraded(
        declared in arb_valid_transport_suitability(),
        client in arb_client_transport(),
    ) {
        let preflight = transport_preflight(&declared, &client);
        let has_non_tier_warning = preflight
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);

        if !has_non_tier_warning {
            prop_assert!(preflight.upgrade_hints.is_empty());
        } else {
            for hinted in &preflight.upgrade_hints {
                prop_assert!(*hinted > client.carrier);
                prop_assert!(hinted.pushes());
                prop_assert!(!declared.degraded_carriers.contains(hinted));
                prop_assert!(hinted.bidirectional() || declared.supports_asymmetric);
            }
        }
    }

    #[test]
    fn transport_preflight_poll_slower_than_tick_exact_threshold(
        carrier in arb_carrier(),
        poll_interval_ms in 0_u32..=5000_u32,
        target_tick_hz in 1_u32..=MAX_TICK_HZ,
    ) {
        let declared = TransportSuitability {
            latency_class: LatencyClass::Realtime,
            target_tick_hz: Some(target_tick_hz),
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        let client = ClientTransport {
            carrier,
            poll_interval_ms: Some(poll_interval_ms),
            rtt_ms: None,
            carrier_tier: None,
        };
        let preflight = transport_preflight(&declared, &client);
        let has_poll_slow = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick);
        let expected = !carrier.pushes()
            && u64::from(poll_interval_ms) * u64::from(target_tick_hz) > 1000;
        prop_assert_eq!(has_poll_slow, expected);
    }

    #[test]
    fn ecs_workload_fixture_bounds_and_digest_determinism(
        e1 in 1_u64..=10_000_u64,
        u1 in 1_u64..=10_000_u64,
        e2 in 1_u64..=10_000_u64,
        u2 in 1_u64..=10_000_u64,
    ) {
        prop_assert_eq!(EcsWorkloadFixture::new(0, u1), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(e1, 0), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(1, u64::MAX / 17 + 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let f1 = EcsWorkloadFixture::new(e1, u1);
        let f2 = EcsWorkloadFixture::new(e2, u2);
        prop_assert!(f1.is_ok());
        prop_assert!(f2.is_ok());
        if let (Ok(a), Ok(b)) = (f1, f2) {
            prop_assert_eq!(a.entity_count(), e1);
            prop_assert_eq!(a.updates_per_batch(), u1);
            prop_assert_eq!(a.update_operations_per_batch(), e1 * u1);

            let d1 = a.digest();
            let d1_again = a.digest();
            let d2 = b.digest();
            prop_assert_eq!(&d1, &d1_again);
            prop_assert_eq!(d1.len(), 64);
            prop_assert!(d1.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
            if (e1, u1) == (e2, u2) {
                prop_assert_eq!(d1, d2);
            } else {
                prop_assert_ne!(d1, d2);
            }
        }
    }

    #[test]
    fn ecs_workload_fixture_run_batch_matches_closed_form_checksum(
        entity_count in 1_u64..=64_u64,
        updates_per_batch in 1_u64..=64_u64,
    ) {
        let fixture = EcsWorkloadFixture::new(entity_count, updates_per_batch);
        prop_assert!(fixture.is_ok());
        if let Ok(f) = fixture {
            let mut expected = 0_u64;
            for id in 0..entity_count {
                let vel = (id % 17) + 1;
                let final_pos = id + updates_per_batch * vel;
                expected = expected.wrapping_add(final_pos);
            }
            let first = f.run_batch();
            let second = f.run_batch();
            prop_assert_eq!(first, Ok(expected));
            prop_assert_eq!(second, Ok(expected));
        }
    }
}
