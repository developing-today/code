//! Property-based edge-case tests for [`id_worlds::attachment_dispatch`].

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z][a-z0-9_-]{1,16}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("id-1".to_owned()).boxed())
}

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn setup_dispatch(entity_id: &str, owner: &str, class_name: &str) -> AttachmentDispatch {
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
) -> Result<LibraryOffer, TestCaseError> {
    let version = LibraryVersion::parse(&format!("{major}.{minor}.{patch}"))
        .map_err(|err| TestCaseError::fail(format!("version parse failed: {err:?}")))?;
    Ok(LibraryOffer {
        library_id: library_id.to_owned(),
        version,
        requirements: cap_set(&["chat.say"]),
        declares_migration: false,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn unattached_invocation_fails_closed_with_matching_refusal_display(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
    ) {
        let dispatch = setup_dispatch(&entity_id, &owner, "genre");
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());

        let err = dispatch.resolve_invocation(&entity_id, &library_id);
        prop_assert_eq!(
            &err,
            &Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );
        if let Err(refusal) = err {
            let rendered = refusal.to_string();
            prop_assert!(rendered.contains(&entity_id));
            prop_assert!(rendered.contains(&library_id));
        }
    }

    #[test]
    fn staged_attach_invisible_before_tick_and_visible_after_tick(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
        major in 1u64..10u64,
        minor in 0u64..20u64,
        patch in 0u64..20u64,
    ) {
        let mut dispatch = setup_dispatch(&entity_id, &owner, "genre");
        let offer = make_offer(&library_id, major, minor, patch)?;
        let expected_version = offer.version.clone();

        dispatch
            .attach(&owner, &entity_id, offer)
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;

        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());

        dispatch.begin_tick();

        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        let active = dispatch
            .resolve_invocation(&entity_id, &library_id)
            .map_err(|err| TestCaseError::fail(format!("resolve_invocation failed: {err}")))?;
        prop_assert_eq!(&active.version, &expected_version);
    }

    #[test]
    fn staged_detach_keeps_prior_snapshot_intact_until_next_tick(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
    ) {
        let mut dispatch = setup_dispatch(&entity_id, &owner, "genre");
        let offer = make_offer(&library_id, 1, 0, 0)?;

        dispatch
            .attach(&owner, &entity_id, offer)
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;
        dispatch.begin_tick();

        let earlier_snapshot = dispatch.snapshot().clone();
        prop_assert!(earlier_snapshot.is_attached(&entity_id, &library_id));

        dispatch
            .detach(&owner, &entity_id, &library_id)
            .map_err(|err| TestCaseError::fail(format!("detach failed: {err:?}")))?;

        // Still attached in the current tick before begin_tick.
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_ok());

        dispatch.begin_tick();

        // Detached in the new tick, while earlier_snapshot remains unchanged.
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());
        prop_assert!(earlier_snapshot.is_attached(&entity_id, &library_id));
    }

    #[test]
    fn entity_reregistration_preserves_active_attachment_across_ticks(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
    ) {
        let mut dispatch = setup_dispatch(&entity_id, &owner, "genre");
        let offer = make_offer(&library_id, 2, 1, 0)?;
        dispatch
            .attach(&owner, &entity_id, offer)
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;
        dispatch.begin_tick();

        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner,
            held_caps: cap_set(&["chat.say", "records.read"]),
        });
        dispatch.begin_tick();

        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_ok());
    }

    #[test]
    fn refused_attach_above_ceiling_never_stages_across_tick_boundary(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
    ) {
        let mut dispatch = setup_dispatch(&entity_id, &owner, "genre");
        let version = LibraryVersion::parse("1.0.0")
            .map_err(|err| TestCaseError::fail(format!("version parse failed: {err:?}")))?;
        let offer = LibraryOffer {
            library_id: library_id.clone(),
            version,
            requirements: cap_set(&["records.write"]),
            declares_migration: false,
        };

        let res = dispatch.attach(&owner, &entity_id, offer);
        prop_assert!(res.is_err());
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());
    }
}
