//! Cross-module property-based tests for `storage_needs`, `library_attach`,
//! and `population_budget` (run `2026-12-25T01:04:05Z`, `Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, NeedKind, StorageNeedsError, storage_needs_from_app_toml,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn storage_needs_enum_round_trips_and_location_field_rejection(
        kind_idx in 0usize..NeedKind::ALL.len(),
        ord_idx in 0usize..JournalOrdering::ALL.len(),
        loc_idx in 0usize..LOCATION_FIELDS.len(),
        max_bytes in 1u64..1_000_000u64,
    ) {
        let kind = NeedKind::ALL[kind_idx];
        let ord = JournalOrdering::ALL[ord_idx];
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        prop_assert_eq!(kind.is_durable(), !matches!(kind, NeedKind::EphemeralSessionScratch));

        // Current contract (storage_needs.rs `storage_needs_from_app_toml`):
        // needs live under `[storage.needs.<name>]`; a `[storage.<name>]`
        // table is not examined and yields an empty `StorageNeeds`.
        let valid_toml = format!(
            "[storage.needs.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n"
        );
        let parsed = storage_needs_from_app_toml(&valid_toml);
        prop_assert!(parsed.is_ok());
        if let Ok(needs) = parsed {
            prop_assert!(needs.is_ephemeral_only());
            prop_assert!(!needs.is_empty());
        }

        let forbidden = LOCATION_FIELDS[loc_idx];
        let bad_toml = format!(
            "[storage.needs.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n{forbidden} = \"/tmp/nope\"\n"
        );
        let err = storage_needs_from_app_toml(&bad_toml);
        prop_assert!(matches!(err, Err(StorageNeedsError::LocationField { .. })), "expected StorageNeedsError::LocationField");
    }

    #[test]
    fn library_version_round_trip_and_attachment_tick_lifecycle(
        major in 0u64..100u64,
        minor in 0u64..100u64,
        patch in 0u64..100u64,
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        entity_id in "ent_[a-z0-9]{1,8}",
        lib_id in "lib_[a-z0-9]{1,8}",
    ) {
        let ver = LibraryVersion { major, minor, patch };
        let rendered = ver.to_string();
        prop_assert_eq!(LibraryVersion::parse(&rendered), Ok(ver));
        prop_assert!(LibraryVersion::parse("not-a-version").is_err());

        let mut ceiling = BTreeSet::new();
        ceiling.insert("cap.read".to_string());
        let mut class_authors = BTreeSet::new();
        class_authors.insert("actor_allowed".to_string());
        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("agent".to_string(), class_authors);

        let mut reg = AttachmentRegistry::new(ceiling, attach_capable);
        let mut held = BTreeSet::new();
        held.insert("cap.read".to_string());
        reg.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "agent".to_string(),
            owner: "owner_1".to_string(),
            held_caps: held,
        });

        let mut reqs = BTreeSet::new();
        reqs.insert("cap.read".to_string());
        let offer = LibraryOffer {
            library_id: lib_id.clone(),
            version: ver,
            requirements: reqs,
            declares_migration: false,
        };

        // Unknown entity is refused.
        prop_assert_eq!(
            reg.attach("actor_allowed", "missing_ent", offer.clone()),
            Err(AttachRefusal::UnknownEntity)
        );
        // Unauthorized actor is refused.
        prop_assert!(matches!(
            reg.attach("actor_denied", &entity_id, offer.clone()),
            Err(AttachRefusal::NotAuthorized { .. })
        ), "expected AttachRefusal::NotAuthorized");
        // Authorized actor stages attachment; becomes active on begin_tick.
        prop_assert_eq!(reg.attach("actor_allowed", &entity_id, offer), Ok(()));
        let snap = reg.begin_tick();
        prop_assert!(snap.is_attached(&entity_id, &lib_id));
        prop_assert_eq!(
            snap.resolve(&entity_id, &lib_id).map(|a| a.version),
            Some(ver)
        );

        prop_assert_eq!(reg.put_state(&entity_id, &lib_id, payload.clone()), Ok(()));
        prop_assert_eq!(reg.get_state(&entity_id, &lib_id), Some(payload.as_slice()));
    }

    #[test]
    fn population_cap_and_event_meter_window_invariants(
        cap in 1u32..8u32,
        extra in 1u32..4u32,
        events in 1u32..6u32,
        window_secs in 10u64..3600u64,
        now_secs in 10_000u64..1_000_000u64,
    ) {
        let mut caps = BTreeMap::new();
        caps.insert("worker".to_string(), cap);
        let mut budgets = BTreeMap::new();
        budgets.insert(
            "worker".to_string(),
            EventBudget {
                events,
                window_secs,
            },
        );
        let policy = PopulationPolicy {
            population_caps: caps,
            event_budgets: budgets,
        };

        let mut pop = StandingPopulation::new();
        for i in 0..cap {
            let key = format!("m_{i}");
            prop_assert_eq!(pop.admit(&policy, "worker", &key), Ok(()));
            // Re-admitting the same member is idempotent.
            prop_assert_eq!(pop.admit(&policy, "worker", &key), Ok(()));
        }
        prop_assert_eq!(pop.count("worker"), cap as usize);
        prop_assert_eq!(pop.remaining_capacity(&policy, "worker"), Some(0));

        for j in 0..extra {
            let overflow_key = format!("overflow_{j}");
            prop_assert!(matches!(
                pop.admit(&policy, "worker", &overflow_key),
                Err(PopulationRefusal::CapReached { .. })
            ), "expected PopulationRefusal::CapReached");
        }
        prop_assert!(pop.release("worker", "m_0"));
        prop_assert_eq!(pop.remaining_capacity(&policy, "worker"), Some(1));

        let mut meter = EventMeter::new();
        let aligned_start = now_secs - (now_secs % window_secs);
        for step in 0..events {
            let c = meter.charge(&policy, "worker", now_secs);
            prop_assert!(c.is_allowed());
            prop_assert_eq!(
                c,
                Charge::Charged {
                    remaining: events - step - 1
                }
            );
        }
        let exhausted = meter.charge(&policy, "worker", now_secs);
        prop_assert!(exhausted.is_exhausted());
        if let Charge::Exhausted(notice) = exhausted {
            prop_assert_eq!(notice.used, events);
            prop_assert_eq!(notice.limit, events);
            prop_assert_eq!(notice.resets_at_secs, aligned_start.saturating_add(window_secs));
        }

        // Advancing to next window resets the budget and allows pruning.
        let next_window = aligned_start.saturating_add(window_secs);
        prop_assert_eq!(meter.remaining(&policy, "worker", next_window), Some(events));
        prop_assert_eq!(meter.prune_expired(&policy, next_window), 1);
    }
}
