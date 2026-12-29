//! Property-based tests for `id_worlds::attachment_dispatch`.
//!
//! Covers tick-boundary isolation of staged attach/detach requests,
//! immutable snapshot preservation across detaches, fail-closed
//! `resolve_invocation` refusal consistency with `resolve`/`is_attached`,
//! and capability-ceiling enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn cap_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn make_dispatch(entity_id: &str, ceiling: &[&str], held: &[&str]) -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("genre".to_owned(), cap_set(&["author-a"]));
    let mut dispatch = AttachmentDispatch::new(cap_set(ceiling), attach_capable);
    dispatch.register_entity(EntityRecord {
        entity_id: entity_id.to_owned(),
        class: "genre".to_owned(),
        owner: "owner-1".to_owned(),
        held_caps: cap_set(held),
    });
    dispatch
}

fn make_offer(lib_id: &str, major: u64, minor: u64, patch: u64, reqs: &[&str]) -> LibraryOffer {
    LibraryOffer {
        library_id: lib_id.to_owned(),
        version: LibraryVersion::parse(&format!("{major}.{minor}.{patch}")).unwrap(),
        requirements: cap_set(reqs),
        declares_migration: false,
    }
}

proptest! {
    #[test]
    fn staged_attach_and_detach_respect_tick_boundaries_and_prior_snapshots(
        entity_id in "[a-z][a-z0-9-]{1,10}",
        lib_id in "[a-z][a-z0-9-]{1,10}",
        major in 1u64..10,
        minor in 0u64..10,
        patch in 0u64..10,
    ) {
        let mut dispatch = make_dispatch(
            &entity_id,
            &["chat.say", "records.read"],
            &["chat.say", "records.read"],
        );

        // Initially absent: all three query methods agree
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve(&entity_id, &lib_id).is_none());
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &lib_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: lib_id.clone(),
            })
        );

        // Stage attach: still invisible before begin_tick()
        let offer = make_offer(&lib_id, major, minor, patch, &["chat.say"]);
        let expected_ver = offer.version.clone();
        dispatch.attach("owner-1", &entity_id, offer).unwrap();
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &lib_id).is_err());

        // Advance tick: attachment is now live
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));
        let active = dispatch.resolve_invocation(&entity_id, &lib_id).unwrap();
        prop_assert_eq!(&active.version, &expected_ver);
        let in_flight_snapshot = dispatch.snapshot().clone();

        // Stage detach: still live in current tick AND in captured snapshot
        dispatch.detach("owner-1", &entity_id, &lib_id).unwrap();
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &lib_id).is_ok());

        // Advance tick: now detached in dispatch, but in-flight snapshot still resolves it
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &lib_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: lib_id.clone(),
            })
        );
        prop_assert!(in_flight_snapshot.is_attached(&entity_id, &lib_id));
        prop_assert_eq!(
            in_flight_snapshot.resolve(&entity_id, &lib_id).map(|a| &a.version),
            Some(&expected_ver)
        );
    }

    #[test]
    fn refused_attach_above_ceiling_never_activates_across_ticks(
        entity_id in "[a-z][a-z0-9-]{1,10}",
        lib_id in "[a-z][a-z0-9-]{1,10}",
        ticks in 1usize..5,
    ) {
        let mut dispatch = make_dispatch(
            &entity_id,
            &["chat.say"],
            &["chat.say", "records.write"],
        );
        let over_ceiling = make_offer(&lib_id, 1, 0, 0, &["records.write"]);
        prop_assert!(dispatch.attach("owner-1", &entity_id, over_ceiling).is_err());

        for _ in 0..ticks {
            dispatch.begin_tick();
            prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
            prop_assert!(dispatch.resolve_invocation(&entity_id, &lib_id).is_err());
        }
    }

    #[test]
    fn reregistering_entity_preserves_existing_attachments(
        entity_id in "[a-z][a-z0-9-]{1,10}",
        lib_id in "[a-z][a-z0-9-]{1,10}",
    ) {
        let mut dispatch = make_dispatch(
            &entity_id,
            &["chat.say", "records.read"],
            &["chat.say", "records.read"],
        );
        dispatch
            .attach("owner-1", &entity_id, make_offer(&lib_id, 2, 1, 0, &["chat.say"]))
            .unwrap();
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));

        // Re-register entity with same identity
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: cap_set(&["chat.say", "records.read"]),
        });
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &lib_id).is_ok());
    }
}
