//! Property-based integration tests for `id_worlds::attachment_dispatch`
//! covering tick-boundary visibility, `InvocationRefusal::NotAttached`
//! fail-closed semantics, in-flight snapshot isolation across detaches,
//! ceiling-widening refusal isolation, and cross-entity isolation.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn semver_strategy() -> impl Strategy<Value = String> {
    (0u16..20u16, 0u16..20u16, 0u16..20u16)
        .prop_map(|(maj, min, pat)| format!("{maj}.{min}.{pat}"))
}

fn caps(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

fn make_dispatch(entity_id: &str, owner: &str, class: &str) -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert(class.to_string(), caps(&["author-a"]));
    let mut dispatch =
        AttachmentDispatch::new(caps(&["chat.say", "records.read"]), attach_capable);
    dispatch.register_entity(EntityRecord {
        entity_id: entity_id.to_string(),
        class: class.to_string(),
        owner: owner.to_string(),
        held_caps: caps(&["chat.say", "records.read", "records.write"]),
    });
    dispatch
}

proptest! {
    #[test]
    fn prop_staged_attach_hidden_until_begin_tick_then_resolves(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
        version_str in semver_strategy(),
    ) {
        let mut dispatch = make_dispatch(&entity_id, &owner, "genre");
        let parsed_ver = LibraryVersion::parse(&version_str);
        prop_assert!(parsed_ver.is_ok());
        if let Ok(version) = parsed_ver {
            let offer = LibraryOffer {
                library_id: library_id.clone(),
                version: version.clone(),
                requirements: caps(&["chat.say"]),
                declares_migration: false,
            };
            let staged = dispatch.attach(&owner, &entity_id, offer);
            prop_assert!(staged.is_ok());

            // Before tick boundary: staged attach is invisible and fails closed.
            prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
            prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
            let before_err = dispatch.resolve_invocation(&entity_id, &library_id);
            prop_assert_eq!(
                &before_err,
                &Err(InvocationRefusal::NotAttached {
                    entity_id: entity_id.clone(),
                    library_id: library_id.clone(),
                })
            );
            if let Err(refusal) = before_err {
                let msg = refusal.to_string();
                prop_assert!(msg.contains(&entity_id));
                prop_assert!(msg.contains(&library_id));
            }

            // After tick boundary: resolves consistently across all query APIs.
            dispatch.begin_tick();
            prop_assert!(dispatch.is_attached(&entity_id, &library_id));
            prop_assert!(dispatch.resolve(&entity_id, &library_id).is_some());
            let after_ok = dispatch.resolve_invocation(&entity_id, &library_id);
            prop_assert!(after_ok.is_ok());
            if let Ok(active) = after_ok {
                prop_assert_eq!(&active.version, &version);
            }
        }
    }

    #[test]
    fn prop_detach_preserves_in_flight_snapshot_until_next_tick(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
        version_str in semver_strategy(),
    ) {
        let mut dispatch = make_dispatch(&entity_id, &owner, "genre");
        let parsed_ver = LibraryVersion::parse(&version_str);
        prop_assert!(parsed_ver.is_ok());
        if let Ok(version) = parsed_ver {
            let offer = LibraryOffer {
                library_id: library_id.clone(),
                version,
                requirements: caps(&["chat.say"]),
                declares_migration: false,
            };
            prop_assert!(dispatch.attach(&owner, &entity_id, offer).is_ok());
            dispatch.begin_tick();

            let in_flight = dispatch.snapshot().clone();
            prop_assert!(dispatch.detach(&owner, &entity_id, &library_id).is_ok());

            // Mid-tick: detach is staged, current tick still resolves.
            prop_assert!(dispatch.is_attached(&entity_id, &library_id));
            prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_ok());

            // Next tick: live dispatch refuses, in-flight snapshot still resolves.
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
    }

    #[test]
    fn prop_refused_ceiling_widening_attach_never_resolves(
        entity_id in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
        version_str in semver_strategy(),
    ) {
        let mut dispatch = make_dispatch(&entity_id, &owner, "genre");
        let parsed_ver = LibraryVersion::parse(&version_str);
        prop_assert!(parsed_ver.is_ok());
        if let Ok(version) = parsed_ver {
            let offer = LibraryOffer {
                library_id: library_id.clone(),
                version,
                requirements: caps(&["records.write"]),
                declares_migration: false,
            };
            prop_assert!(dispatch.attach(&owner, &entity_id, offer).is_err());
            dispatch.begin_tick();
            prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
            prop_assert_eq!(
                dispatch.resolve_invocation(&entity_id, &library_id),
                Err(InvocationRefusal::NotAttached {
                    entity_id,
                    library_id,
                })
            );
        }
    }

    #[test]
    fn prop_attachments_do_not_bleed_across_entities(
        entity_a in ident_strategy(),
        entity_b in ident_strategy(),
        library_id in ident_strategy(),
        owner in ident_strategy(),
    ) {
        prop_assume!(entity_a != entity_b);
        let mut dispatch = make_dispatch(&entity_a, &owner, "genre");
        dispatch.register_entity(EntityRecord {
            entity_id: entity_b.clone(),
            class: "genre".to_string(),
            owner: owner.clone(),
            held_caps: caps(&["chat.say", "records.read"]),
        });
        let parsed_ver = LibraryVersion::parse("1.0.0");
        prop_assert!(parsed_ver.is_ok());
        if let Ok(version) = parsed_ver {
            let offer = LibraryOffer {
                library_id: library_id.clone(),
                version,
                requirements: caps(&["chat.say"]),
                declares_migration: false,
            };
            prop_assert!(dispatch.attach(&owner, &entity_a, offer).is_ok());
            dispatch.begin_tick();

            prop_assert!(dispatch.is_attached(&entity_a, &library_id));
            prop_assert!(dispatch.resolve_invocation(&entity_a, &library_id).is_ok());

            prop_assert!(!dispatch.is_attached(&entity_b, &library_id));
            prop_assert_eq!(
                dispatch.resolve_invocation(&entity_b, &library_id),
                Err(InvocationRefusal::NotAttached {
                    entity_id: entity_b,
                    library_id,
                })
            );
        }
    }
}
