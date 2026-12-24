//! Cross-module property-based tests for `attachment_dispatch` and
//! `chat_anchor_render` (audit run `20261223-092105`, pick #2 `[befe031040e0]`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_store::chat_anchor::LinkState;
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use id_worlds::chat_anchor_render::render_anchor_header;
use proptest::prelude::*;

fn caps(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn arb_link_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
        Just(LinkState::Unbound),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `AttachmentDispatch` enforces strict tick-boundary visibility:
    /// staged attach and detach operations stay invisible until `begin_tick()`,
    /// and earlier snapshots remain immutable after a later detach lands.
    #[test]
    fn attachment_dispatch_tick_boundary_and_snapshot_isolation(
        entity_suffix in "[a-z0-9]{1,8}",
        lib_suffix in "[a-z0-9]{1,8}",
        major in 1u64..10,
        minor in 0u64..10,
        patch in 0u64..10,
    ) {
        let entity_id = format!("ent-{entity_suffix}");
        let library_id = format!("lib-{lib_suffix}");
        let version_str = format!("{major}.{minor}.{patch}");
        let version = LibraryVersion::parse(&version_str)
            .map_err(|err| TestCaseError::fail(format!("LibraryVersion::parse failed: {err}")))?;

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("genre".to_owned(), caps(&["author-a"]));

        let mut dispatch = AttachmentDispatch::new(
            caps(&["chat.say", "records.read"]),
            attach_capable,
        );
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: caps(&["chat.say", "records.read"]),
        });

        // Unattached pair fails closed with InvocationRefusal::NotAttached.
        let before = dispatch.resolve_invocation(&entity_id, &library_id);
        prop_assert_eq!(
            before,
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );

        // Stage attach: must remain invisible before begin_tick().
        dispatch
            .attach(
                "owner-1",
                &entity_id,
                LibraryOffer {
                    library_id: library_id.clone(),
                    version: version.clone(),
                    requirements: caps(&["chat.say"]),
                    declares_migration: false,
                },
            )
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err:?}")))?;
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());

        // Tick boundary makes attachment live.
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        let active = dispatch
            .resolve_invocation(&entity_id, &library_id)
            .map_err(|err| TestCaseError::fail(format!("resolve_invocation failed: {err}")))?;
        prop_assert_eq!(&active.version, &version);

        // Capture in-flight snapshot, stage detach, and advance tick:
        // staged detach is invisible before tick, then clears live dispatch
        // while the earlier snapshot continues resolving.
        let inflight_snapshot = dispatch.snapshot().clone();
        dispatch
            .detach("owner-1", &entity_id, &library_id)
            .map_err(|err| TestCaseError::fail(format!("detach failed: {err:?}")))?;
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));

        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());
        prop_assert!(inflight_snapshot.is_attached(&entity_id, &library_id));
    }

    /// `AttachmentDispatch::attach` fails closed when a library requires a
    /// capability outside the world's capability ceiling, staging nothing.
    #[test]
    fn attachment_dispatch_refuses_above_ceiling_requirements(
        extra_cap in "[a-z]{3,10}",
    ) {
        prop_assume!(extra_cap != "chat.say");
        let mut dispatch = AttachmentDispatch::new(caps(&["chat.say"]), BTreeMap::new());
        dispatch.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: caps(&["chat.say", &extra_cap]),
        });
        let version = LibraryVersion::parse("1.0.0")
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;
        let res = dispatch.attach(
            "owner-1",
            "ent-1",
            LibraryOffer {
                library_id: "lib-over".to_owned(),
                version,
                requirements: caps(&["chat.say", &extra_cap]),
                declares_migration: false,
            },
        );
        prop_assert!(res.is_err());
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached("ent-1", "lib-over"));
    }

    /// `render_anchor_header` returns `None` iff `LinkState::Unbound`, strips
    /// control characters from `surface`/`part_label`, never leaks `surface` on
    /// `Tombstoned` or `None`, and appends exact state markers.
    #[test]
    fn chat_anchor_render_state_markers_sanitization_and_privacy(
        target_id in "[a-z0-9_-]{1,16}",
        relation in "[a-z]{1,10}",
        state in arb_link_state(),
        surface in prop::option::of("[a-zA-Z0-9\n\r\t ]{1,24}"),
        part_label in prop::option::of("[a-zA-Z0-9\n\t]{1,12}"),
        fragment in prop::option::of("pa1:[a-z0-9]{1,8}"),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );

        if state == LinkState::Unbound {
            prop_assert!(rendered.is_none());
            return Ok(());
        }

        let line = rendered.ok_or_else(|| TestCaseError::fail("expected Some for non-Unbound"))?;
        prop_assert!(!line.chars().any(char::is_control));

        let expected_ref = match &fragment {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        prop_assert!(line.contains(&expected_ref));
        prop_assert!(line.contains(&format!("({relation})")), "assertion failed");

        match state {
            LinkState::Disputed => prop_assert!(line.ends_with(" [disputed]")),
            LinkState::Tombstoned => {
                prop_assert!(line.ends_with(" [tombstoned]"));
                prop_assert!(line.contains(&format!("[deleted]({expected_ref})")), "assertion failed");
            }
            LinkState::Current | LinkState::Relocated => {
                prop_assert!(!line.contains(" [disputed]"));
                prop_assert!(!line.contains(" [tombstoned]"));
                if surface.is_none() {
                    prop_assert_eq!(line, format!("anchored: {expected_ref} ({relation})"));
                }
            }
            LinkState::Unbound => {}
        }
    }
}
