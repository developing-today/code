//! Property-based tests for `id_worlds::attachment_dispatch` tick-boundary
//! snapshot isolation, staged attach/detach visibility, fail-closed invocation
//! refusal, and entity re-registration (`src/attachment_dispatch.rs`, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}".prop_map(String::from)
}

fn caps(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn make_dispatch(entity_id: &str, owner: &str) -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("genre".to_owned(), caps(&["author-a"]));
    let mut dispatch = AttachmentDispatch::new(caps(&["chat.say", "records.read"]), attach_capable);
    dispatch.register_entity(EntityRecord {
        entity_id: entity_id.to_owned(),
        class: "genre".to_owned(),
        owner: owner.to_owned(),
        held_caps: caps(&["chat.say", "records.read"]),
    });
    dispatch
}

fn make_offer(
    library_id: &str,
    major: u64,
    minor: u64,
    patch: u64,
) -> Result<LibraryOffer, TestCaseError> {
    let ver_str = format!("{major}.{minor}.{patch}");
    let version = match LibraryVersion::parse(&ver_str) {
        Ok(v) => v,
        Err(err) => {
            return Err(TestCaseError::fail(format!(
                "version parse failed: {err:?}"
            )));
        }
    };
    Ok(LibraryOffer {
        library_id: library_id.to_owned(),
        version,
        requirements: caps(&["chat.say"]),
        declares_migration: false,
    })
}

proptest! {
    #[test]
    fn staged_attach_invisible_until_begin_tick_then_resolves(
        entity_id in arb_ident(),
        owner in arb_ident(),
        library_id in arb_ident(),
        major in 1u64..10,
        minor in 0u64..20,
        patch in 0u64..20,
    ) {
        let mut dispatch = make_dispatch(&entity_id, &owner);
        let offer = make_offer(&library_id, major, minor, patch)?;
        let expected_version = offer.version.clone();

        // Unattached pair fails closed with NotAttached naming both ids.
        let initial_err = dispatch.resolve_invocation(&entity_id, &library_id);
        prop_assert_eq!(
            &initial_err,
            &Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );
        if let Err(err) = initial_err {
            let msg = err.to_string();
            prop_assert!(msg.contains(&entity_id));
            prop_assert!(msg.contains(&library_id));
        }

        // Staging an attach does not affect the current tick's snapshot.
        prop_assert_eq!(dispatch.attach(&owner, &entity_id, offer), Ok(()));
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());

        // Advancing the tick makes the attachment visible and resolvable.
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        let active = match dispatch.resolve_invocation(&entity_id, &library_id) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("expected resolved attachment: {err}"))),
        };
        prop_assert_eq!(&active.version, &expected_version);
    }

    #[test]
    fn staged_detach_preserves_in_flight_snapshot_until_next_tick(
        entity_id in arb_ident(),
        owner in arb_ident(),
        library_id in arb_ident(),
    ) {
        let mut dispatch = make_dispatch(&entity_id, &owner);
        let offer = make_offer(&library_id, 1, 0, 0)?;

        prop_assert_eq!(dispatch.attach(&owner, &entity_id, offer), Ok(()));
        dispatch.begin_tick();

        // Capture snapshot for an in-flight invocation.
        let in_flight = dispatch.snapshot().clone();
        prop_assert!(in_flight.is_attached(&entity_id, &library_id));

        // Stage detach: current tick still resolves until begin_tick.
        prop_assert_eq!(dispatch.detach(&owner, &entity_id, &library_id), Ok(()));
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_ok());

        // After begin_tick, live dispatch refuses, while in-flight snapshot still resolves.
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());
        prop_assert!(in_flight.is_attached(&entity_id, &library_id));
        prop_assert!(in_flight.resolve(&entity_id, &library_id).is_some());
    }

    #[test]
    fn reregistering_entity_preserves_active_attachments_across_ticks(
        entity_id in arb_ident(),
        owner_a in arb_ident(),
        owner_b in arb_ident(),
        library_id in arb_ident(),
    ) {
        prop_assume!(owner_a != owner_b);
        let mut dispatch = make_dispatch(&entity_id, &owner_a);
        let offer = make_offer(&library_id, 2, 1, 0)?;

        prop_assert_eq!(dispatch.attach(&owner_a, &entity_id, offer), Ok(()));
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));

        // Re-registering the entity with a new owner leaves existing attachment intact.
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner: owner_b,
            held_caps: caps(&["chat.say", "records.read"]),
        });
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_ok());
    }
}
