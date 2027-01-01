//! Property-based tests for `id_worlds::attachment_dispatch` tick-boundary
//! isolation, snapshot immutability across multi-entity/multi-library
//! sequences, re-registration preservation, and fail-closed refusal checks.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn cap_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn make_offer(
    lib_id: &str,
    major: u64,
    minor: u64,
    patch: u64,
    reqs: &[&str],
) -> Option<LibraryOffer> {
    let version = LibraryVersion::parse(&format!("{major}.{minor}.{patch}")).ok()?;
    Some(LibraryOffer {
        library_id: lib_id.to_owned(),
        version,
        requirements: cap_set(reqs),
        declares_migration: false,
    })
}

fn make_multi_entity_dispatch() -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("genre".to_owned(), cap_set(&["author-a"]));
    let mut dispatch =
        AttachmentDispatch::new(cap_set(&["chat.say", "records.read"]), attach_capable);
    for (eid, owner) in [("entity-1", "owner-1"), ("entity-2", "owner-2")] {
        dispatch.register_entity(EntityRecord {
            entity_id: eid.to_owned(),
            class: "genre".to_owned(),
            owner: owner.to_owned(),
            held_caps: cap_set(&["chat.say", "records.read"]),
        });
    }
    dispatch
}

proptest! {
    #[test]
    fn staged_attach_and_detach_isolated_until_begin_tick(
        entity_idx in 0usize..2usize,
        lib_id in "lib-[a-z0-9]{2,8}",
        major in 1u64..10u64,
        minor in 0u64..10u64,
        patch in 0u64..10u64,
    ) {
        let entities = [("entity-1", "owner-1"), ("entity-2", "owner-2")];
        let (entity_id, owner) = entities[entity_idx];
        let (other_entity, _) = entities[1 - entity_idx];

        let mut dispatch = make_multi_entity_dispatch();
        let offer = make_offer(&lib_id, major, minor, patch, &["chat.say"]);
        prop_assert!(offer.is_some());
        if let Some(off) = offer {
            let expected_version = off.version.clone();

            // Before attach: fail-closed refusal matches resolve/is_attached.
            prop_assert!(!dispatch.is_attached(entity_id, &lib_id));
            prop_assert!(dispatch.resolve(entity_id, &lib_id).is_none());
            let pre_err = dispatch.resolve_invocation(entity_id, &lib_id);
            prop_assert_eq!(
                &pre_err,
                &Err(InvocationRefusal::NotAttached {
                    entity_id: entity_id.to_owned(),
                    library_id: lib_id.clone(),
                })
            );
            if let Err(ref err) = pre_err {
                prop_assert_eq!(
                    err.to_string(),
                    format!("library {lib_id} is not attached to entity {entity_id} in the current tick")
                );
            }

            // Stage attach: invisible in current tick.
            prop_assert!(dispatch.attach(owner, entity_id, off).is_ok());
            prop_assert!(!dispatch.is_attached(entity_id, &lib_id));
            prop_assert!(dispatch.resolve_invocation(entity_id, &lib_id).is_err());

            // Advance tick: attachment becomes visible on target entity only.
            dispatch.begin_tick();
            prop_assert!(dispatch.is_attached(entity_id, &lib_id));
            prop_assert!(!dispatch.is_attached(other_entity, &lib_id));
            let active = dispatch.resolve_invocation(entity_id, &lib_id);
            prop_assert!(active.is_ok());
            if let Ok(att) = active {
                prop_assert_eq!(&att.version, &expected_version);
            }

            // Capture snapshot before staging detach.
            let prior_snapshot = dispatch.snapshot().clone();

            // Stage detach: still active in current tick, and prior snapshot stays intact.
            prop_assert!(dispatch.detach(owner, entity_id, &lib_id).is_ok());
            prop_assert!(dispatch.is_attached(entity_id, &lib_id));
            prop_assert!(dispatch.resolve_invocation(entity_id, &lib_id).is_ok());

            // Advance tick: live dispatch detaches, while prior_snapshot keeps resolving.
            dispatch.begin_tick();
            prop_assert!(!dispatch.is_attached(entity_id, &lib_id));
            prop_assert!(dispatch.resolve_invocation(entity_id, &lib_id).is_err());
            prop_assert!(prior_snapshot.is_attached(entity_id, &lib_id));
            prop_assert!(prior_snapshot.resolve(entity_id, &lib_id).is_some());
        }
    }

    #[test]
    fn refused_attach_stages_nothing_across_ticks(
        lib_id in "lib-[a-z0-9]{2,8}",
        bad_actor in "intruder-[a-z0-9]{2,6}",
        major in 1u64..5u64,
    ) {
        let mut dispatch = make_multi_entity_dispatch();

        // 1. Unauthorized actor is refused and stages nothing.
        if let Some(off) = make_offer(&lib_id, major, 0, 0, &["chat.say"]) {
            prop_assert!(dispatch.attach(&bad_actor, "entity-1", off).is_err());
        }
        // 2. Capability exceeding world ceiling is refused and stages nothing.
        if let Some(off) = make_offer(&lib_id, major, 1, 0, &["records.write"]) {
            prop_assert!(dispatch.attach("owner-1", "entity-1", off).is_err());
        }

        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached("entity-1", &lib_id));
        prop_assert!(dispatch.resolve("entity-1", &lib_id).is_none());
        prop_assert!(dispatch.resolve_invocation("entity-1", &lib_id).is_err());
    }

    #[test]
    fn entity_reregistration_preserves_active_attachments(
        lib_ids in prop::collection::btree_set("lib-[a-z0-9]{2,6}", 1..5),
        new_owner in "owner-[a-z0-9]{2,6}",
    ) {
        let mut dispatch = make_multi_entity_dispatch();
        for lib_id in &lib_ids {
            if let Some(off) = make_offer(lib_id, 1, 0, 0, &["chat.say"]) {
                prop_assert!(dispatch.attach("owner-1", "entity-1", off).is_ok());
            }
        }
        dispatch.begin_tick();

        // Re-register entity-1 with a new owner record.
        dispatch.register_entity(EntityRecord {
            entity_id: "entity-1".to_owned(),
            class: "genre".to_owned(),
            owner: new_owner,
            held_caps: cap_set(&["chat.say", "records.read"]),
        });
        dispatch.begin_tick();

        for lib_id in &lib_ids {
            prop_assert!(dispatch.is_attached("entity-1", lib_id));
            prop_assert!(dispatch.resolve("entity-1", lib_id).is_some());
            prop_assert!(dispatch.resolve_invocation("entity-1", lib_id).is_ok());
        }
    }

    #[test]
    fn resolve_is_attached_and_resolve_invocation_stay_in_lockstep(
        ops in prop::collection::vec(
            (0usize..3usize, 0usize..2usize, 0usize..3usize),
            1..20,
        ),
    ) {
        let entities = [("entity-1", "owner-1"), ("entity-2", "owner-2")];
        let libs = ["lib-alpha", "lib-beta", "lib-gamma"];
        let mut dispatch = make_multi_entity_dispatch();

        for (op, e_idx, l_idx) in ops {
            let (eid, owner) = entities[e_idx];
            let lid = libs[l_idx];
            match op {
                0 => {
                    if let Some(off) = make_offer(lid, 1, 0, 0, &["chat.say"]) {
                        let _ = dispatch.attach(owner, eid, off);
                    }
                }
                1 => {
                    let _ = dispatch.detach(owner, eid, lid);
                }
                _ => {
                    dispatch.begin_tick();
                }
            }

            // Lockstep invariant across all (entity, library) pairs after every step.
            for &(check_e, _) in &entities {
                for &check_l in &libs {
                    let is_att = dispatch.is_attached(check_e, check_l);
                    let res = dispatch.resolve(check_e, check_l);
                    let inv = dispatch.resolve_invocation(check_e, check_l);
                    prop_assert_eq!(is_att, res.is_some());
                    prop_assert_eq!(is_att, inv.is_ok());
                    if let (Some(a), Ok(b)) = (res, inv) {
                        prop_assert_eq!(a, b);
                    }
                }
            }
        }
    }
}
