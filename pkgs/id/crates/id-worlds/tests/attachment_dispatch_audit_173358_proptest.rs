//! Property-based audit tests for `id_worlds::attachment_dispatch`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/attachment_dispatch.rs`.
//! Run: `gemini-id-worlds-audit-20261227-173358` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn semver_strategy() -> impl Strategy<Value = String> {
    (0u16..10u16, 0u16..20u16, 0u16..20u16)
        .prop_map(|(maj, min, pat)| format!("{maj}.{min}.{pat}"))
}

fn make_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn build_dispatch(
    entity_id: &str,
    class: &str,
    owner: &str,
    author: &str,
) -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert(class.to_owned(), make_set(&[author]));
    let mut dispatch = AttachmentDispatch::new(make_set(&["chat.say", "records.read"]), attach_capable);
    dispatch.register_entity(EntityRecord {
        entity_id: entity_id.to_owned(),
        class: class.to_owned(),
        owner: owner.to_owned(),
        held_caps: make_set(&["chat.say", "records.read", "records.write"]),
    });
    dispatch
}

fn parse_version(raw: &str) -> Result<LibraryVersion, TestCaseError> {
    LibraryVersion::parse(raw).map_err(|err| TestCaseError::fail(format!("version parse failed: {err:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_staged_attach_is_invisible_until_begin_tick_then_resolves_consistently(
        entity_id in ident_strategy(),
        class in ident_strategy(),
        owner in ident_strategy(),
        author in ident_strategy(),
        library_id in ident_strategy(),
        version_str in semver_strategy(),
        use_author in any::<bool>(),
    ) {
        let mut dispatch = build_dispatch(&entity_id, &class, &owner, &author);
        let version = parse_version(&version_str)?;
        let actor = if use_author { author.as_str() } else { owner.as_str() };

        let offer = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: make_set(&["chat.say"]),
            declares_migration: false,
        };
        if let Err(err) = dispatch.attach(actor, &entity_id, offer) {
            return Err(TestCaseError::fail(format!("authorized attach failed: {err:?}")));
        }

        // Before begin_tick, staged attach is invisible across all read methods.
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );

        // After begin_tick, all read methods agree on the active attachment.
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        let resolved = match dispatch.resolve(&entity_id, &library_id) {
            Some(att) => att,
            None => return Err(TestCaseError::fail("expected resolved attachment after begin_tick")),
        };
        let invoked = match dispatch.resolve_invocation(&entity_id, &library_id) {
            Ok(att) => att,
            Err(err) => return Err(TestCaseError::fail(format!("resolve_invocation failed: {err}"))),
        };
        prop_assert_eq!(resolved, invoked);
        prop_assert_eq!(&invoked.version, &version);
    }

    #[test]
    fn prop_detach_preserves_in_flight_snapshot_while_next_tick_fails_closed(
        entity_id in ident_strategy(),
        class in ident_strategy(),
        owner in ident_strategy(),
        author in ident_strategy(),
        library_id in ident_strategy(),
        version_str in semver_strategy(),
    ) {
        let mut dispatch = build_dispatch(&entity_id, &class, &owner, &author);
        let version = parse_version(&version_str)?;

        let offer = LibraryOffer {
            library_id: library_id.clone(),
            version,
            requirements: make_set(&["records.read"]),
            declares_migration: false,
        };
        if let Err(err) = dispatch.attach(&owner, &entity_id, offer) {
            return Err(TestCaseError::fail(format!("attach failed: {err:?}")));
        }
        dispatch.begin_tick();

        let in_flight = dispatch.snapshot().clone();
        if let Err(err) = dispatch.detach(&owner, &entity_id, &library_id) {
            return Err(TestCaseError::fail(format!("detach failed: {err:?}")));
        }

        // Mid-tick detach does not affect the current tick's snapshot.
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_ok());

        // After the tick boundary, the new tick refuses invocation while the saved snapshot still resolves.
        dispatch.begin_tick();
        prop_assert!(in_flight.is_attached(&entity_id, &library_id));
        prop_assert!(in_flight.resolve(&entity_id, &library_id).is_some());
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
    fn prop_ceiling_violation_and_unauthorized_actor_never_materialize_across_ticks(
        entity_id in ident_strategy(),
        class in ident_strategy(),
        owner in ident_strategy(),
        author in ident_strategy(),
        intruder in ident_strategy(),
        library_id in ident_strategy(),
        version_str in semver_strategy(),
    ) {
        prop_assume!(intruder != owner && intruder != author);
        let mut dispatch = build_dispatch(&entity_id, &class, &owner, &author);
        let version = parse_version(&version_str)?;

        // Capability above world ceiling is refused.
        let widening = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: make_set(&["records.write"]),
            declares_migration: false,
        };
        prop_assert!(dispatch.attach(&owner, &entity_id, widening).is_err());

        // Unauthorized actor is refused even when capability requirements fit the ceiling.
        let valid_offer = LibraryOffer {
            library_id: library_id.clone(),
            version,
            requirements: make_set(&["chat.say"]),
            declares_migration: false,
        };
        prop_assert!(dispatch.attach(&intruder, &entity_id, valid_offer.clone()).is_err());

        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());

        // Once authorized attach lands, intruder cannot detach it.
        if let Err(err) = dispatch.attach(&owner, &entity_id, valid_offer) {
            return Err(TestCaseError::fail(format!("owner attach failed: {err:?}")));
        }
        dispatch.begin_tick();
        prop_assert!(dispatch.detach(&intruder, &entity_id, &library_id).is_err());
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
    }

    #[test]
    fn prop_entity_reregistration_preserves_active_attachment(
        entity_id in ident_strategy(),
        class in ident_strategy(),
        owner in ident_strategy(),
        new_owner in ident_strategy(),
        author in ident_strategy(),
        library_id in ident_strategy(),
        version_str in semver_strategy(),
    ) {
        let mut dispatch = build_dispatch(&entity_id, &class, &owner, &author);
        let version = parse_version(&version_str)?;

        let offer = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: make_set(&["chat.say"]),
            declares_migration: false,
        };
        if let Err(err) = dispatch.attach(&owner, &entity_id, offer) {
            return Err(TestCaseError::fail(format!("attach failed: {err:?}")));
        }
        dispatch.begin_tick();

        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class,
            owner: new_owner,
            held_caps: make_set(&["chat.say"]),
        });
        dispatch.begin_tick();

        let att = match dispatch.resolve_invocation(&entity_id, &library_id) {
            Ok(att) => att,
            Err(err) => return Err(TestCaseError::fail(format!("attachment lost on reregister: {err}"))),
        };
        prop_assert_eq!(&att.version, &version);
    }
}
