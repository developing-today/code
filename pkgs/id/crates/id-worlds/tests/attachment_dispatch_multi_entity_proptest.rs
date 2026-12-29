//! Complementary property-based tests for `id_worlds::attachment_dispatch`
//! covering multi-entity isolation, per-class author scoping, same-tick
//! attach/detach cancellation, and `InvocationRefusal` display invariants (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{AttachRefusal, EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn cap_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn build_offer(
    lib_id: &str,
    major: u64,
    minor: u64,
    patch: u64,
    reqs: &[&str],
) -> Result<LibraryOffer, TestCaseError> {
    let version = LibraryVersion::parse(&format!("{major}.{minor}.{patch}"))
        .map_err(|err| TestCaseError::fail(format!("version parse failed: {err}")))?;
    Ok(LibraryOffer {
        library_id: lib_id.to_owned(),
        version,
        requirements: cap_set(reqs),
        declares_migration: false,
    })
}

fn assert_query_triad_consistent(
    dispatch: &AttachmentDispatch,
    entity_id: &str,
    library_id: &str,
) -> Result<(), TestCaseError> {
    let attached = dispatch.is_attached(entity_id, library_id);
    let resolved = dispatch.resolve(entity_id, library_id);
    let invocation = dispatch.resolve_invocation(entity_id, library_id);

    prop_assert_eq!(attached, resolved.is_some());
    prop_assert_eq!(attached, invocation.is_ok());
    if !attached {
        prop_assert_eq!(
            invocation,
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.to_owned(),
                library_id: library_id.to_owned(),
            })
        );
    }
    Ok(())
}

proptest! {
    /// Attaching and detaching on one `(entity, library)` pair never leaks
    /// across sibling entities or sibling libraries before or after `begin_tick`.
    #[test]
    fn multi_entity_and_multi_library_isolation_across_ticks(
        entity_suffix_a in "[a-z0-9]{1,8}",
        entity_suffix_b in "[a-z0-9]{1,8}",
        lib_suffix_1 in "[a-z0-9]{1,8}",
        lib_suffix_2 in "[a-z0-9]{1,8}",
        major in 1u64..20,
        minor in 0u64..20,
    ) {
        let entity_a = format!("ent-a-{entity_suffix_a}");
        let entity_b = format!("ent-b-{entity_suffix_b}");
        let lib_1 = format!("lib-1-{lib_suffix_1}");
        let lib_2 = format!("lib-2-{lib_suffix_2}");

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("genre".to_owned(), cap_set(&["author-a"]));
        let mut dispatch =
            AttachmentDispatch::new(cap_set(&["chat.say", "records.read"]), attach_capable);
        for entity_id in [&entity_a, &entity_b] {
            dispatch.register_entity(EntityRecord {
                entity_id: entity_id.clone(),
                class: "genre".to_owned(),
                owner: "owner-1".to_owned(),
                held_caps: cap_set(&["chat.say", "records.read"]),
            });
        }

        let offer_1 = build_offer(&lib_1, major, minor, 0, &["chat.say"])?;
        let ver_1 = offer_1.version.clone();
        dispatch
            .attach("owner-1", &entity_a, offer_1)
            .map_err(|err| TestCaseError::fail(format!("attach lib_1 failed: {err:?}")))?;
        dispatch.begin_tick();

        prop_assert!(dispatch.is_attached(&entity_a, &lib_1));
        prop_assert!(!dispatch.is_attached(&entity_a, &lib_2));
        prop_assert!(!dispatch.is_attached(&entity_b, &lib_1));
        prop_assert!(!dispatch.is_attached(&entity_b, &lib_2));
        let active_1 = dispatch
            .resolve_invocation(&entity_a, &lib_1)
            .map_err(|err| TestCaseError::fail(format!("resolve active_1 failed: {err}")))?;
        prop_assert_eq!(&active_1.version, &ver_1);

        // Stage attach on (entity_b, lib_2) and detach on (entity_a, lib_1) in same tick.
        let offer_2 = build_offer(&lib_2, major, minor, 1, &["records.read"])?;
        let ver_2 = offer_2.version.clone();
        dispatch
            .attach("owner-1", &entity_b, offer_2)
            .map_err(|err| TestCaseError::fail(format!("attach lib_2 failed: {err:?}")))?;
        dispatch
            .detach("owner-1", &entity_a, &lib_1)
            .map_err(|err| TestCaseError::fail(format!("detach lib_1 failed: {err:?}")))?;

        // Before tick boundary: old state holds.
        prop_assert!(dispatch.is_attached(&entity_a, &lib_1));
        prop_assert!(!dispatch.is_attached(&entity_b, &lib_2));

        dispatch.begin_tick();

        // After tick boundary: swap landed cleanly with zero cross-talk.
        prop_assert!(!dispatch.is_attached(&entity_a, &lib_1));
        prop_assert!(!dispatch.is_attached(&entity_a, &lib_2));
        prop_assert!(!dispatch.is_attached(&entity_b, &lib_1));
        prop_assert!(dispatch.is_attached(&entity_b, &lib_2));
        let active_2 = dispatch
            .resolve_invocation(&entity_b, &lib_2)
            .map_err(|err| TestCaseError::fail(format!("resolve active_2 failed: {err}")))?;
        prop_assert_eq!(&active_2.version, &ver_2);

        for ent in [&entity_a, &entity_b] {
            for lib in [&lib_1, &lib_2] {
                assert_query_triad_consistent(&dispatch, ent, lib)?;
            }
        }
    }

    /// Attach-capable authors are scoped strictly to their registered entity
    /// class and cannot attach to entities of another class; strangers are
    /// always refused with `AttachRefusal::NotAuthorized`.
    #[test]
    fn class_author_authorization_is_scoped_to_matching_entity_class(
        lib_id in "[a-z][a-z0-9-]{1,10}",
        stranger in "stranger-[a-z0-9]{1,8}",
    ) {
        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("class-a".to_owned(), cap_set(&["author-a"]));
        attach_capable.insert("class-b".to_owned(), cap_set(&["author-b"]));
        let mut dispatch = AttachmentDispatch::new(cap_set(&["chat.say"]), attach_capable);
        dispatch.register_entity(EntityRecord {
            entity_id: "ent-a".to_owned(),
            class: "class-a".to_owned(),
            owner: "owner-a".to_owned(),
            held_caps: cap_set(&["chat.say"]),
        });
        dispatch.register_entity(EntityRecord {
            entity_id: "ent-b".to_owned(),
            class: "class-b".to_owned(),
            owner: "owner-b".to_owned(),
            held_caps: cap_set(&["chat.say"]),
        });

        let cross_class = dispatch.attach(
            "author-a",
            "ent-b",
            build_offer(&lib_id, 1, 0, 0, &["chat.say"])?,
        );
        prop_assert_eq!(
            cross_class,
            Err(AttachRefusal::NotAuthorized {
                actor: "author-a".to_owned(),
            })
        );

        let stranger_attempt = dispatch.attach(
            &stranger,
            "ent-a",
            build_offer(&lib_id, 1, 0, 0, &["chat.say"])?,
        );
        prop_assert_eq!(
            stranger_attempt,
            Err(AttachRefusal::NotAuthorized { actor: stranger })
        );

        // Authorized class author can stage both attach and detach on matching class.
        dispatch
            .attach(
                "author-a",
                "ent-a",
                build_offer(&lib_id, 1, 0, 0, &["chat.say"])?,
            )
            .map_err(|err| TestCaseError::fail(format!("author-a attach failed: {err:?}")))?;
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached("ent-a", &lib_id));
        prop_assert!(!dispatch.is_attached("ent-b", &lib_id));

        dispatch
            .detach("author-a", "ent-a", &lib_id)
            .map_err(|err| TestCaseError::fail(format!("author-a detach failed: {err:?}")))?;
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached("ent-a", &lib_id));
    }

    /// Staging an attach and immediately staging a detach within the same tick
    /// leaves the attachment absent before and after the tick boundary.
    #[test]
    fn same_tick_attach_then_detach_cancels_before_boundary(
        entity_id in "[a-z][a-z0-9-]{1,10}",
        lib_id in "[a-z][a-z0-9-]{1,10}",
    ) {
        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("genre".to_owned(), cap_set(&["author-a"]));
        let mut dispatch = AttachmentDispatch::new(cap_set(&["chat.say"]), attach_capable);
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: cap_set(&["chat.say"]),
        });

        dispatch
            .attach(
                "owner-1",
                &entity_id,
                build_offer(&lib_id, 1, 0, 0, &["chat.say"])?,
            )
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;
        dispatch
            .detach("owner-1", &entity_id, &lib_id)
            .map_err(|err| TestCaseError::fail(format!("same-tick detach failed: {err:?}")))?;

        assert_query_triad_consistent(&dispatch, &entity_id, &lib_id)?;
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));

        dispatch.begin_tick();
        assert_query_triad_consistent(&dispatch, &entity_id, &lib_id)?;
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
    }

    /// `InvocationRefusal::Display` always names both `entity_id` and
    /// `library_id` and states that the library is not attached.
    #[test]
    fn invocation_refusal_display_names_pair(
        entity_id in "[a-z][a-z0-9-]{1,12}",
        library_id in "[a-z][a-z0-9-]{1,12}",
    ) {
        let dispatch = AttachmentDispatch::new(BTreeSet::new(), BTreeMap::new());
        let err = match dispatch.resolve_invocation(&entity_id, &library_id) {
            Ok(_) => return Err(TestCaseError::fail("empty dispatch must refuse invocation")),
            Err(err) => err,
        };
        prop_assert_eq!(
            &err,
            &InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            }
        );
        let rendered = err.to_string();
        prop_assert!(rendered.contains(&entity_id));
        prop_assert!(rendered.contains(&library_id));
        prop_assert!(rendered.contains("not attached"));
    }
}
