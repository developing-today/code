//! Property-based tests for `population_budget`, `library_attach`, and `cap_class`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, InertReason, LibraryOffer, LibraryVersion,
    StateDecisionRefusal,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #[test]
    fn standing_population_cap_idempotence_and_over_cap(
        cap in 0_u32..8,
        extra in 1_u32..5,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("worker".to_owned(), cap);
        let mut pop = StandingPopulation::new();

        for i in 0..cap {
            let key = format!("agent-{i}");
            prop_assert_eq!(pop.admit(&policy, "worker", &key), Ok(()));
            // Re-admitting an already-standing key is idempotent and does not consume another slot.
            prop_assert_eq!(pop.admit(&policy, "worker", &key), Ok(()));
        }
        prop_assert_eq!(pop.count("worker"), cap as usize);

        // Next distinct key hits CapReached.
        for j in 0..extra {
            let key = format!("overflow-{j}");
            prop_assert_eq!(
                pop.admit(&policy, "worker", &key),
                Err(PopulationRefusal::CapReached {
                    role: "worker".to_owned(),
                    cap,
                })
            );
        }

        // Lowering cap reports over_cap without evicting existing members.
        if cap > 0 {
            let mut stricter = PopulationPolicy::default();
            stricter.population_caps.insert("worker".to_owned(), cap - 1);
            prop_assert_eq!(
                pop.over_cap(&stricter),
                vec![("worker".to_owned(), cap as usize, cap - 1)]
            );
            prop_assert!(pop.release("worker", "agent-0"));
            prop_assert_eq!(pop.count("worker"), (cap - 1) as usize);
            prop_assert!(pop.over_cap(&stricter).is_empty());
        }
    }

    #[test]
    fn event_meter_window_alignment_and_reset(
        limit in 1_u32..10,
        window_secs in 10_u64..3_600,
        base_window_idx in 1_u64..1_000,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "speaker".to_owned(),
            EventBudget {
                events: limit,
                window_secs,
            },
        );
        let mut meter = EventMeter::new();
        let start = base_window_idx * window_secs;

        // Uncapped role is always Unlimited.
        prop_assert_eq!(meter.charge(&policy, "uncapped", start), Charge::Unlimited);

        for i in 0..limit {
            let res = meter.charge(&policy, "speaker", start + (i as u64 % window_secs));
            prop_assert_eq!(
                res,
                Charge::Charged {
                    remaining: limit - i - 1,
                }
            );
        }

        // Next charge in the same window is Exhausted with resets_at_secs == start + window_secs.
        let exhausted = meter.charge(&policy, "speaker", start + window_secs - 1);
        prop_assert!(matches!(
            exhausted,
            Charge::Exhausted(ref n)
                if n.role == "speaker" && n.used == limit && n.limit == limit && n.resets_at_secs == start + window_secs
        ));
        prop_assert_eq!(meter.exhausted(&policy, start + window_secs - 1).len(), 1);

        // Next aligned window resets cleanly.
        let next_win = start + window_secs;
        prop_assert!(meter.exhausted(&policy, next_win).is_empty());
        prop_assert_eq!(
            meter.charge(&policy, "speaker", next_win),
            Charge::Charged {
                remaining: limit - 1,
            }
        );
    }

    #[test]
    fn library_version_parse_and_attachment_lifecycle(
        major in 1_u64..10,
        minor in 0_u64..10,
        patch in 0_u64..10,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let v = LibraryVersion { major, minor, patch };
        let formatted = v.to_string();
        prop_assert_eq!(LibraryVersion::parse(&formatted), Ok(v));
        prop_assert!(LibraryVersion::parse("not-a-version").is_err());

        let ceiling = BTreeSet::from(["kv.get".to_owned(), "layout.self".to_owned()]);
        let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "widget".to_owned(),
            owner: "alice".to_owned(),
            held_caps: BTreeSet::from(["kv.get".to_owned()]),
        });

        // Unauthorized actor is refused.
        let ok_offer = LibraryOffer {
            library_id: "lib-hash".to_owned(),
            version: v,
            requirements: BTreeSet::from(["kv.get".to_owned()]),
            declares_migration: false,
        };
        prop_assert_eq!(
            reg.attach("mallory", "ent-1", ok_offer.clone()),
            Err(AttachRefusal::NotAuthorized {
                actor: "mallory".to_owned(),
            })
        );

        // Capability widening outside (held ∩ ceiling) is refused exhaustively.
        let wide_offer = LibraryOffer {
            library_id: "lib-hash".to_owned(),
            version: v,
            requirements: BTreeSet::from(["kv.get".to_owned(), "http.fetch".to_owned()]),
            declares_migration: false,
        };
        prop_assert_eq!(
            reg.attach("alice", "ent-1", wide_offer),
            Err(AttachRefusal::CapabilityWidening {
                widening: BTreeSet::from(["http.fetch".to_owned()]),
            })
        );

        // Staged attach takes effect only at begin_tick; prior snapshot stays unchanged.
        let snap_before = reg.begin_tick();
        prop_assert!(!snap_before.is_attached("ent-1", "lib-hash"));
        prop_assert_eq!(reg.attach("alice", "ent-1", ok_offer.clone()), Ok(()));
        prop_assert_eq!(
            reg.attach("alice", "ent-1", ok_offer.clone()),
            Err(AttachRefusal::AlreadyAttached { version: v })
        );
        let snap_attached = reg.begin_tick();
        prop_assert!(!snap_before.is_attached("ent-1", "lib-hash"));
        prop_assert!(snap_attached.is_attached("ent-1", "lib-hash"));

        // Write state, then major upgrade parks state for owner-only adopt/drop.
        prop_assert_eq!(reg.put_state("ent-1", "lib-hash", payload.clone()), Ok(()));
        prop_assert_eq!(reg.get_state("ent-1", "lib-hash"), Some(payload.as_slice()));

        let next_major = LibraryOffer {
            library_id: "lib-hash".to_owned(),
            version: LibraryVersion {
                major: major + 1,
                minor: 0,
                patch: 0,
            },
            requirements: BTreeSet::from(["kv.get".to_owned()]),
            declares_migration: false,
        };
        prop_assert_eq!(reg.attach("alice", "ent-1", next_major), Ok(()));
        let _ = reg.begin_tick();
        prop_assert_eq!(reg.get_state("ent-1", "lib-hash"), None);
        let inert = reg.inert_entries("ent-1", "lib-hash", major);
        prop_assert_eq!(inert.len(), 1);
        prop_assert_eq!(inert[0].reason, InertReason::MajorParked);

        // Non-owner cannot adopt; owner can adopt into new major version.
        prop_assert_eq!(
            reg.adopt_parked("mallory", "ent-1", "lib-hash", major),
            Err(StateDecisionRefusal::NotOwner {
                actor: "mallory".to_owned(),
            })
        );
        prop_assert_eq!(reg.adopt_parked("alice", "ent-1", "lib-hash", major), Ok(()));
        prop_assert_eq!(reg.get_state("ent-1", "lib-hash"), Some(payload.as_slice()));
    }

    #[test]
    fn cap_class_table_and_fail_closed_unknown_resolution(
        idx in 0_usize..CAP_CLASSES.len(),
        unknown in "unknown_class_[a-z0-9]{4,12}",
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert_eq!(entry.disclosing(), entry.id != CLASS_NONE);

        prop_assert_eq!(cap_class(&unknown), None);
        prop_assert_eq!(resolve_cap_class(&unknown), &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&unknown), &UNKNOWN_CAP_CLASS);
    }
}
