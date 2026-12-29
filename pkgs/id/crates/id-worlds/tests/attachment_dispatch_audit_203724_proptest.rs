//! Property-based audit tests for `id_worlds::attachment_dispatch`.
//!
//! Exercises tick-boundary staging invisibility for `attach` and `detach`,
//! immutable `TickSnapshot` isolation for in-flight invocations, multi-entity /
//! multi-library isolation, entity re-registration attachment preservation,
//! fail-closed capability-ceiling refusals, and `InvocationRefusal` invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn make_dispatch(entity_ids: &[String]) -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("genre".to_owned(), cap_set(&["author-a"]));
    let mut dispatch = AttachmentDispatch::new(
        cap_set(&["chat.say", "records.read"]),
        attach_capable,
    );
    for id in entity_ids {
        dispatch.register_entity(EntityRecord {
            entity_id: id.clone(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: cap_set(&["chat.say", "records.read", "records.write"]),
        });
    }
    dispatch
}

fn make_offer(
    library_id: &str,
    major: u32,
    minor: u32,
    patch: u32,
    reqs: &[&str],
) -> Result<LibraryOffer, TestCaseError> {
    let ver_str = format!("{major}.{minor}.{patch}");
    let version = LibraryVersion::parse(&ver_str)
        .map_err(|err| TestCaseError::fail(format!("version parse failed for {ver_str}: {err}")))?;
    Ok(LibraryOffer {
        library_id: library_id.to_owned(),
        version,
        requirements: cap_set(reqs),
        declares_migration: false,
    })
}

proptest! {
    #[test]
    fn staged_attach_and_detach_remain_invisible_until_tick_boundary(
        entity_id in "[a-z][a-z0-9_-]{1,16}",
        library_id in "[a-z][a-z0-9_-]{1,16}",
        major in 1u32..=9u32,
        minor in 0u32..=20u32,
        patch in 0u32..=20u32,
    ) {
        let mut dispatch = make_dispatch(std::slice::from_ref(&entity_id));
        let offer = make_offer(&library_id, major, minor, patch, &["chat.say"])?;
        let expected_version = offer.version.clone();

        dispatch
            .attach("owner-1", &entity_id, offer)
            .map_err(|err| TestCaseError::fail(format!("attach unexpectedly refused: {err:?}")))?;

        // Staged attach must remain invisible until begin_tick().
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );

        let before_tick_snap = dispatch.snapshot().clone();
        dispatch.begin_tick();

        // Earlier snapshot stays empty; current tick resolves cleanly.
        prop_assert!(!before_tick_snap.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        let active = dispatch
            .resolve_invocation(&entity_id, &library_id)
            .map_err(|err| TestCaseError::fail(format!("expected active attachment: {err}")))?;
        prop_assert_eq!(&active.version, &expected_version);
        prop_assert_eq!(dispatch.resolve(&entity_id, &library_id), Some(active));

        // Capture in-flight snapshot, stage detach, verify current tick still resolves.
        let in_flight = dispatch.snapshot().clone();
        dispatch
            .detach("owner-1", &entity_id, &library_id)
            .map_err(|err| TestCaseError::fail(format!("detach unexpectedly refused: {err:?}")))?;
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));

        // After tick boundary, new snapshot stops resolving while in-flight keeps resolving.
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

    #[test]
    fn multi_entity_and_multi_library_isolation_across_ticks(
        mask in any::<[bool; 4]>(),
        detach_first in any::<bool>(),
    ) {
        let entities = vec!["ent-a".to_owned(), "ent-b".to_owned()];
        let libs = ["lib-x", "lib-y"];
        let mut dispatch = make_dispatch(&entities);

        let pairs = [
            ("ent-a", libs[0]),
            ("ent-a", libs[1]),
            ("ent-b", libs[0]),
            ("ent-b", libs[1]),
        ];

        for (idx, &(ent, lib)) in pairs.iter().enumerate() {
            if mask[idx] {
                let offer = make_offer(lib, 1, 0, 0, &["records.read"])?;
                dispatch
                    .attach("owner-1", ent, offer)
                    .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;
            }
        }
        dispatch.begin_tick();

        for (idx, &(ent, lib)) in pairs.iter().enumerate() {
            prop_assert_eq!(dispatch.is_attached(ent, lib), mask[idx]);
            prop_assert_eq!(dispatch.resolve(ent, lib).is_some(), mask[idx]);
            prop_assert_eq!(dispatch.resolve_invocation(ent, lib).is_ok(), mask[idx]);
        }

        if detach_first && mask[0] {
            dispatch
                .detach("owner-1", pairs[0].0, pairs[0].1)
                .map_err(|err| TestCaseError::fail(format!("detach failed: {err:?}")))?;
            dispatch.begin_tick();
            prop_assert!(!dispatch.is_attached(pairs[0].0, pairs[0].1));
            for (idx, &(ent, lib)) in pairs.iter().enumerate().skip(1) {
                prop_assert_eq!(dispatch.is_attached(ent, lib), mask[idx]);
            }
        }
    }

    #[test]
    fn reregistering_entity_preserves_existing_attachments_across_ticks(
        entity_id in "[a-z][a-z0-9_-]{1,12}",
        library_id in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let mut dispatch = make_dispatch(std::slice::from_ref(&entity_id));
        let offer = make_offer(&library_id, 2, 1, 0, &["chat.say"])?;
        dispatch
            .attach("owner-1", &entity_id, offer)
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));

        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: cap_set(&["chat.say", "records.read"]),
        });
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
    }

    #[test]
    fn refused_attach_stages_nothing_and_leaves_snapshot_unchanged(
        entity_id in "[a-z][a-z0-9_-]{1,12}",
        library_id in "[a-z][a-z0-9_-]{1,12}",
        wrong_actor in any::<bool>(),
    ) {
        let mut dispatch = make_dispatch(std::slice::from_ref(&entity_id));
        let (actor, reqs): (&str, &[&str]) = if wrong_actor {
            ("intruder-9", &["chat.say"])
        } else {
            ("owner-1", &["records.write"])
        };
        let offer = make_offer(&library_id, 1, 0, 0, reqs)?;
        let res = dispatch.attach(actor, &entity_id, offer);
        prop_assert!(res.is_err());

        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id,
                library_id,
            })
        );
    }

    #[test]
    fn invocation_refusal_display_names_entity_and_library(
        entity_id in "[a-z0-9:_-]{1,24}",
        library_id in "[a-z0-9:_-]{1,24}",
    ) {
        let refusal = InvocationRefusal::NotAttached {
            entity_id: entity_id.clone(),
            library_id: library_id.clone(),
        };
        let msg = format!("{refusal}");
        prop_assert!(msg.contains(&entity_id));
        prop_assert!(msg.contains(&library_id));
        let err_ref: &dyn std::error::Error = &refusal;
        prop_assert!(err_ref.source().is_none());
    }
}

#[test]
fn empty_dispatch_fails_closed_and_implements_debug() {
    let dispatch = AttachmentDispatch::new(BTreeSet::new(), BTreeMap::new());
    assert!(!dispatch.is_attached("any-entity", "any-lib"));
    assert!(dispatch.resolve("any-entity", "any-lib").is_none());
    assert_eq!(
        dispatch.resolve_invocation("any-entity", "any-lib"),
        Err(InvocationRefusal::NotAttached {
            entity_id: "any-entity".to_owned(),
            library_id: "any-lib".to_owned(),
        })
    );
    let dbg = format!("{dispatch:?}");
    assert!(dbg.contains("AttachmentDispatch"));
}
