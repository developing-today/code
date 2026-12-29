//! Cross-module property-based tests for `world_agents`, `surface_host`, and `library_attach`.
//!
//! Run 53 (`20261224-095852z`), Refs #20785, Refs #4403.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
    StateWriteRefusal,
};
use id_caps::surface_host::SurfaceHost;
use id_caps::work_surfaces::WorkSurfaces;
use id_caps::world_agents::{ConcurrencyCaps, WorldAgents};
use proptest::prelude::*;

const CAP_POOL: [&str; 5] = [
    "chat.read",
    "chat.write",
    "world.records",
    "world.presence",
    "world.storage",
];

fn subset_from_mask(mask: u8) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (bit, &cap) in CAP_POOL.iter().enumerate() {
        if (mask & (1u8 << bit)) != 0 {
            out.insert(cap.to_owned());
        }
    }
    out
}

proptest! {
    #[test]
    fn prop_library_version_parse_display_roundtrip_and_order(
        major in 0u64..=10_000u64,
        minor in 0u64..=10_000u64,
        patch in 0u64..=10_000u64,
        other_major in 0u64..=10_000u64,
    ) {
        let v = LibraryVersion { major, minor, patch };
        let rendered = v.to_string();
        prop_assert_eq!(LibraryVersion::parse(&rendered), Ok(v));

        // 1-component and 2-component shorthand parses zero-fill trailing fields.
        prop_assert_eq!(
            LibraryVersion::parse(&major.to_string()),
            Ok(LibraryVersion { major, minor: 0, patch: 0 })
        );
        prop_assert_eq!(
            LibraryVersion::parse(&format!("{major}.{minor}")),
            Ok(LibraryVersion { major, minor, patch: 0 })
        );

        // Lexicographic ordering agrees with tuple comparison.
        let v2 = LibraryVersion { major: other_major, minor, patch };
        prop_assert_eq!(v.cmp(&v2), (major, minor, patch).cmp(&(other_major, minor, patch)));

        // Malformed strings are refused.
        prop_assert!(LibraryVersion::parse("").is_err());
        prop_assert!(LibraryVersion::parse(&format!("{major}.{minor}.{patch}.1")).is_err(), "expected match");
        prop_assert!(LibraryVersion::parse(&format!("v{major}.{minor}.{patch}")).is_err(), "expected match");
    }

    #[test]
    fn prop_attachment_registry_intersection_ceiling_and_tick_snapshot(
        ceiling_mask in 0u8..32u8,
        held_mask in 0u8..32u8,
        req_mask in 0u8..32u8,
        major in 1u64..=5u64,
    ) {
        let ceiling = subset_from_mask(ceiling_mask);
        let held_caps = subset_from_mask(held_mask);
        let requirements = subset_from_mask(req_mask);

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("npc".to_owned(), BTreeSet::from(["author-a".to_owned()]));
        let mut reg = AttachmentRegistry::new(ceiling.clone(), attach_capable);

        let offer = LibraryOffer {
            library_id: "lib-pathfind".to_owned(),
            version: LibraryVersion { major, minor: 0, patch: 0 },
            requirements: requirements.clone(),
            declares_migration: false,
        };

        // Unknown entity is refused before authorization or intersection checks.
        prop_assert_eq!(
            reg.attach("owner-1", "ent-1", offer.clone()),
            Err(AttachRefusal::UnknownEntity)
        );

        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "npc".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: held_caps.clone(),
        });

        // Unauthorized actor is refused.
        prop_assert!(matches!(
            reg.attach("intruder", "ent-1", offer.clone()),
            Err(AttachRefusal::NotAuthorized { .. })
        ), "expected Err");

        let permitted: BTreeSet<String> = held_caps.intersection(&ceiling).cloned().collect();
        let fits = requirements.is_subset(&permitted);

        let res = reg.attach("author-a", "ent-1", offer);
        if fits {
            prop_assert!(res.is_ok());
            // Staged attach is not active until begin_tick().
            prop_assert!(reg.attachment("ent-1", "lib-pathfind").is_none());

            let snap = reg.begin_tick();
            prop_assert!(snap.is_attached("ent-1", "lib-pathfind"));
            let active = snap.resolve("ent-1", "lib-pathfind").expect("resolved in snapshot");
            prop_assert_eq!(active.version.major, major);
            prop_assert_eq!(&active.requirements, &requirements);
        } else {
            prop_assert!(res.is_err());
            let snap = reg.begin_tick();
            prop_assert!(!snap.is_attached("ent-1", "lib-pathfind"));
        }
    }

    #[test]
    fn prop_attachment_registry_state_write_and_detach_parks_inert(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        major in 1u64..=10u64,
    ) {
        let caps = BTreeSet::from(["world.records".to_owned()]);
        let mut reg = AttachmentRegistry::new(caps.clone(), BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-state".to_owned(),
            class: "prop".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: caps.clone(),
        });

        // Writing state before attach is refused.
        prop_assert_eq!(
            reg.put_state("ent-state", "lib-state", payload.clone()),
            Err(StateWriteRefusal::NotAttached)
        );

        let offer = LibraryOffer {
            library_id: "lib-state".to_owned(),
            version: LibraryVersion { major, minor: 0, patch: 0 },
            requirements: caps,
            declares_migration: false,
        };
        reg.attach("owner-1", "ent-state", offer).expect("owner attach succeeds");
        let _ = reg.begin_tick();

        reg.put_state("ent-state", "lib-state", payload.clone())
            .expect("attached put_state succeeds");
        prop_assert_eq!(reg.get_state("ent-state", "lib-state"), Some(payload.as_slice()));

        // Detach + tick removes live attachment and parks state in inert_entries.
        reg.detach("owner-1", "ent-state", "lib-state").expect("detach succeeds");
        let snap = reg.begin_tick();
        prop_assert!(!snap.is_attached("ent-state", "lib-state"));
        prop_assert!(reg.get_state("ent-state", "lib-state").is_none());
        let inert = reg.inert_entries("ent-state", "lib-state", major);
        prop_assert!(!inert.is_empty());
    }

    #[test]
    fn prop_world_agents_concurrency_caps_and_initial_invariants(
        mod_cap in 0u32..=100u32,
        builder_cap in 0u32..=100u32,
        world_suffix in "[a-z0-9]{1,10}",
    ) {
        let empty = ConcurrencyCaps::none();
        prop_assert_eq!(empty.cap("moderator"), None);
        prop_assert_eq!(empty.cap("builder"), None);

        let caps = ConcurrencyCaps::none()
            .with("moderator", mod_cap)
            .with("builder", builder_cap);
        prop_assert_eq!(caps.cap("moderator"), Some(mod_cap));
        prop_assert_eq!(caps.cap("builder"), Some(builder_cap));
        prop_assert_eq!(caps.cap("unknown"), None);

        let world_name = format!("world-{world_suffix}");
        let mut agents = WorldAgents::new(world_name.clone(), caps.clone());
        prop_assert_eq!(agents.world(), world_name.as_str());
        prop_assert_eq!(agents.caps(), &caps);
        prop_assert_eq!(agents.holding("moderator"), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.events().is_empty());

        let updated = ConcurrencyCaps::none().with("moderator", mod_cap.saturating_add(1));
        agents.set_caps(updated.clone());
        prop_assert_eq!(agents.caps(), &updated);
    }

    #[test]
    fn prop_surface_host_serializes_and_roundtrips_work_surfaces(
        world_suffix in "[a-z0-9]{1,10}",
        mod_cap in 1u32..=16u32,
    ) {
        let world_name = format!("world-{world_suffix}");
        let host = SurfaceHost::new(WorkSurfaces::new(world_name.clone()));
        prop_assert!(host.serializes());

        let event_count = host.read(|surfaces| surfaces.events().len());
        prop_assert_eq!(event_count, 0);

        let recovered = host.into_surfaces();
        prop_assert_eq!(recovered.events().len(), 0);

        // Pair with WorldAgents on the same world id to confirm consistent initial state.
        let agents = WorldAgents::new(
            world_name.clone(),
            ConcurrencyCaps::none().with("moderator", mod_cap),
        );
        prop_assert_eq!(agents.world(), world_name.as_str());
        prop_assert_eq!(agents.holding("moderator"), 0);
    }
}
