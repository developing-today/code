//! Property-based tests for [`id_worlds::attachment_dispatch`]
//! (audited in Wave 96, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn make_dispatch(entity_id: &str, owner: &str, class_name: &str) -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert(class_name.to_owned(), cap_set(&["author-a"]));
    let mut dispatch = AttachmentDispatch::new(
        cap_set(&["chat.say", "records.read"]),
        attach_capable,
    );
    dispatch.register_entity(EntityRecord {
        entity_id: entity_id.to_owned(),
        class: class_name.to_owned(),
        owner: owner.to_owned(),
        held_caps: cap_set(&["chat.say", "records.read", "records.write"]),
    });
    dispatch
}

fn make_offer(
    library_id: &str,
    major: u64,
    minor: u64,
    patch: u64,
    requirements: &[&str],
) -> Result<LibraryOffer, TestCaseError> {
    let version_str = format!("{major}.{minor}.{patch}");
    let version = LibraryVersion::parse(&version_str)
        .map_err(|err| TestCaseError::fail(format!("version parse failed: {err:?}")))?;
    Ok(LibraryOffer {
        library_id: library_id.to_owned(),
        version,
        requirements: cap_set(requirements),
        declares_migration: false,
    })
}

proptest! {
    #[test]
    fn unattached_invocation_fails_closed_with_exact_pair_and_display(
        entity_id in id_strategy(),
        library_id in id_strategy(),
    ) {
        let dispatch = make_dispatch(&entity_id, "owner-1", "genre");
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());

        let refusal = dispatch.resolve_invocation(&entity_id, &library_id);
        let expected = InvocationRefusal::NotAttached {
            entity_id: entity_id.clone(),
            library_id: library_id.clone(),
        };
        prop_assert_eq!(refusal, Err(expected.clone()));

        let rendered = expected.to_string();
        prop_assert!(rendered.contains(&entity_id));
        prop_assert!(rendered.contains(&library_id));
    }

    #[test]
    fn staged_attach_and_detach_only_take_effect_across_tick_boundaries(
        entity_id in id_strategy(),
        library_id in id_strategy(),
        major in 1_u64..10_u64,
        minor in 0_u64..20_u64,
        patch in 0_u64..20_u64,
    ) {
        let mut dispatch = make_dispatch(&entity_id, "owner-1", "genre");
        let offer = make_offer(&library_id, major, minor, patch, &["chat.say"])?;
        let expected_version = offer.version.clone();

        dispatch
            .attach("owner-1", &entity_id, offer)
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;

        // Staged attach is invisible before begin_tick.
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());

        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        let Ok(active) = dispatch.resolve_invocation(&entity_id, &library_id) else {
            return Err(TestCaseError::fail("expected active attachment after begin_tick"));
        };
        prop_assert_eq!(active.version.clone(), expected_version);

        // Snapshot cloned for an in-flight invocation survives a subsequent detach + tick.
        let in_flight = dispatch.snapshot().clone();
        dispatch
            .detach("owner-1", &entity_id, &library_id)
            .map_err(|err| TestCaseError::fail(format!("detach failed: {err:?}")))?;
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

    #[test]
    fn ceiling_exceeding_attach_is_refused_and_never_becomes_visible(
        entity_id in id_strategy(),
        library_id in id_strategy(),
        major in 1_u64..10_u64,
    ) {
        let mut dispatch = make_dispatch(&entity_id, "owner-1", "genre");
        let offer = make_offer(&library_id, major, 0, 0, &["records.write"])?;
        prop_assert!(dispatch.attach("owner-1", &entity_id, offer).is_err());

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
}
