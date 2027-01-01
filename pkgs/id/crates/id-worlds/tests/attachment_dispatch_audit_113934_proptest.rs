//! Audit property-based and boundary tests for `id_worlds::attachment_dispatch` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{AttachRefusal, EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use proptest::prelude::*;

fn caps(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn parse_version(major: u32, minor: u32, patch: u32) -> Result<LibraryVersion, TestCaseError> {
    let raw = format!("{major}.{minor}.{patch}");
    LibraryVersion::parse(&raw)
        .map_err(|err| TestCaseError::fail(format!("version {raw} failed to parse: {err:?}")))
}

proptest! {
    #[test]
    fn multi_entity_tick_boundary_isolation_and_snapshot_immutability(
        entity_count in 2usize..=6,
        library_id in "[a-z0-9_-]{1,16}",
        major in 0u32..50,
        minor in 0u32..50,
        patch in 0u32..50,
    ) {
        let mut attach_capable = BTreeMap::new();
        attach_capable.insert(String::from("genre"), caps(&["author-a"]));
        let mut dispatch = AttachmentDispatch::new(caps(&["chat.say", "records.read"]), attach_capable);

        for idx in 0..entity_count {
            dispatch.register_entity(EntityRecord {
                entity_id: format!("entity-{idx}"),
                class: String::from("genre"),
                owner: format!("owner-{idx}"),
                held_caps: caps(&["chat.say", "records.read"]),
            });
        }

        let version = parse_version(major, minor, patch)?;
        let offer_zero = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: caps(&["chat.say"]),
            declares_migration: false,
        };
        let offer_one = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: caps(&["records.read"]),
            declares_migration: false,
        };

        prop_assert!(dispatch.attach("owner-0", "entity-0", offer_zero).is_ok());
        prop_assert!(dispatch.attach("author-a", "entity-1", offer_one).is_ok());

        for idx in 0..entity_count {
            let eid = format!("entity-{idx}");
            prop_assert!(!dispatch.is_attached(&eid, &library_id));
            prop_assert!(dispatch.resolve(&eid, &library_id).is_none());
        }

        dispatch.begin_tick();
        let snap_tick_one = dispatch.snapshot().clone();

        for idx in 0..2 {
            let eid = format!("entity-{idx}");
            prop_assert!(dispatch.is_attached(&eid, &library_id));
            match dispatch.resolve_invocation(&eid, &library_id) {
                Ok(active) => prop_assert_eq!(&active.version, &version),
                Err(err) => return Err(TestCaseError::fail(format!("expected active: {err}"))),
            }
        }
        for idx in 2..entity_count {
            let eid = format!("entity-{idx}");
            prop_assert_eq!(
                dispatch.resolve_invocation(&eid, &library_id),
                Err(InvocationRefusal::NotAttached {
                    entity_id: eid,
                    library_id: library_id.clone(),
                })
            );
        }

        prop_assert!(dispatch.detach("owner-0", "entity-0", &library_id).is_ok());
        // Mid-tick detach stays invisible until begin_tick.
        prop_assert!(dispatch.is_attached("entity-0", &library_id));

        dispatch.begin_tick();
        // Prior tick snapshot remains immutable.
        prop_assert!(snap_tick_one.is_attached("entity-0", &library_id));
        prop_assert!(snap_tick_one.resolve("entity-0", &library_id).is_some());
        // Current tick reflects detach on entity-0 while entity-1 remains active.
        prop_assert!(!dispatch.is_attached("entity-0", &library_id));
        prop_assert!(dispatch.is_attached("entity-1", &library_id));
    }

    #[test]
    fn reregister_entity_preserves_active_attachment_across_ticks(
        entity_id in "[a-z0-9-]{1,16}",
        library_id in "[a-z0-9-]{1,16}",
        new_owner in "new-owner-[a-z0-9]{1,10}",
        major in 0u32..20,
        minor in 0u32..20,
        patch in 0u32..20,
    ) {
        let mut dispatch = AttachmentDispatch::new(caps(&["chat.say"]), BTreeMap::new());
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: String::from("genre"),
            owner: String::from("owner-1"),
            held_caps: caps(&["chat.say"]),
        });

        let version = parse_version(major, minor, patch)?;
        let offer = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: caps(&["chat.say"]),
            declares_migration: false,
        };
        prop_assert!(dispatch.attach("owner-1", &entity_id, offer).is_ok());
        dispatch.begin_tick();

        // Re-register with a new owner; existing attachment must survive.
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: String::from("genre"),
            owner: new_owner.clone(),
            held_caps: BTreeSet::new(),
        });
        dispatch.begin_tick();

        match dispatch.resolve_invocation(&entity_id, &library_id) {
            Ok(active) => prop_assert_eq!(&active.version, &version),
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "attachment should survive entity re-registration: {err}"
                )));
            }
        }

        // Old owner can no longer detach; new owner can.
        prop_assert!(dispatch.detach("owner-1", &entity_id, &library_id).is_err());
        prop_assert!(dispatch.detach(&new_owner, &entity_id, &library_id).is_ok());
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
    }

    #[test]
    fn capability_ceiling_and_actor_authorization_fail_closed(
        stranger in "stranger-[a-z0-9]{1,12}",
        extra_cap in r"above\.[a-z]{1,8}",
        library_id in "[a-z0-9-]{1,16}",
    ) {
        let mut dispatch =
            AttachmentDispatch::new(caps(&["chat.say", "records.read"]), BTreeMap::new());
        let mut held = caps(&["chat.say"]);
        held.insert(extra_cap.clone());
        dispatch.register_entity(EntityRecord {
            entity_id: String::from("entity-1"),
            class: String::from("genre"),
            owner: String::from("owner-1"),
            held_caps: held,
        });

        let version = parse_version(1, 0, 0)?;

        // 1. Unauthorized actor refused.
        let unauth_offer = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: caps(&["chat.say"]),
            declares_migration: false,
        };
        prop_assert_eq!(
            dispatch.attach(&stranger, "entity-1", unauth_offer),
            Err(AttachRefusal::NotAuthorized { actor: stranger })
        );

        // 2. Above world ceiling refused.
        let mut ceiling_reqs = BTreeSet::new();
        ceiling_reqs.insert(extra_cap);
        let ceiling_offer = LibraryOffer {
            library_id: library_id.clone(),
            version: version.clone(),
            requirements: ceiling_reqs,
            declares_migration: false,
        };
        prop_assert!(dispatch.attach("owner-1", "entity-1", ceiling_offer).is_err());

        // 3. In ceiling but not held by entity refused.
        let unheld_offer = LibraryOffer {
            library_id: library_id.clone(),
            version,
            requirements: caps(&["records.read"]),
            declares_migration: false,
        };
        prop_assert!(dispatch.attach("owner-1", "entity-1", unheld_offer).is_err());

        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached("entity-1", &library_id));
        prop_assert_eq!(
            dispatch.resolve_invocation("entity-1", &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: String::from("entity-1"),
                library_id,
            })
        );
    }

    #[test]
    fn resolve_and_resolve_invocation_strict_equivalence(
        ops in prop::collection::vec((0u8..3, 0usize..2, 0usize..2), 0..=24),
    ) {
        let mut dispatch = AttachmentDispatch::new(caps(&["chat.say"]), BTreeMap::new());
        for idx in 0usize..2 {
            dispatch.register_entity(EntityRecord {
                entity_id: format!("e-{idx}"),
                class: String::from("genre"),
                owner: String::from("owner"),
                held_caps: caps(&["chat.say"]),
            });
        }
        let version = parse_version(1, 2, 3)?;

        for (op, e_idx, l_idx) in ops {
            let eid = format!("e-{e_idx}");
            let lid = format!("lib-{l_idx}");
            match op {
                0 => {
                    let offer = LibraryOffer {
                        library_id: lid,
                        version: version.clone(),
                        requirements: caps(&["chat.say"]),
                        declares_migration: false,
                    };
                    let _ = dispatch.attach("owner", &eid, offer);
                }
                1 => {
                    let _ = dispatch.detach("owner", &eid, &lid);
                }
                _ => {
                    dispatch.begin_tick();
                }
            }

            for pe in 0usize..2 {
                for pl in 0usize..2 {
                    let probe_e = format!("e-{pe}");
                    let probe_l = format!("lib-{pl}");
                    let is_att = dispatch.is_attached(&probe_e, &probe_l);
                    let res = dispatch.resolve(&probe_e, &probe_l);
                    let inv = dispatch.resolve_invocation(&probe_e, &probe_l);

                    prop_assert_eq!(is_att, res.is_some());
                    prop_assert_eq!(is_att, inv.is_ok());
                    prop_assert_eq!(dispatch.snapshot().is_attached(&probe_e, &probe_l), is_att);
                    if !is_att {
                        prop_assert_eq!(
                            inv,
                            Err(InvocationRefusal::NotAttached {
                                entity_id: probe_e,
                                library_id: probe_l,
                            })
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn empty_ceiling_and_empty_requirements_attach_and_detach() {
    let mut dispatch = AttachmentDispatch::new(BTreeSet::new(), BTreeMap::new());
    dispatch.register_entity(EntityRecord {
        entity_id: String::from("e-empty"),
        class: String::from("plain"),
        owner: String::from("owner-empty"),
        held_caps: BTreeSet::new(),
    });

    let parsed = LibraryVersion::parse("0.1.0");
    assert!(parsed.is_ok());
    if let Ok(version) = parsed {
        let offer = LibraryOffer {
            library_id: String::from("lib-zero"),
            version: version.clone(),
            requirements: BTreeSet::new(),
            declares_migration: false,
        };
        assert!(dispatch.attach("owner-empty", "e-empty", offer).is_ok());
        assert!(!dispatch.is_attached("e-empty", "lib-zero"));

        dispatch.begin_tick();
        assert!(dispatch.is_attached("e-empty", "lib-zero"));
        assert_eq!(
            dispatch.resolve("e-empty", "lib-zero").map(|a| &a.version),
            Some(&version)
        );

        assert!(
            dispatch
                .detach("owner-empty", "e-empty", "lib-zero")
                .is_ok()
        );
        dispatch.begin_tick();
        assert!(!dispatch.is_attached("e-empty", "lib-zero"));
    }
}

#[test]
fn invocation_refusal_display_error_trait_and_debug_format() {
    let dispatch = AttachmentDispatch::new(BTreeSet::new(), BTreeMap::new());
    let dispatch_dbg = format!("{dispatch:?}");
    assert!(dispatch_dbg.contains("AttachmentDispatch"));

    let refusal = InvocationRefusal::NotAttached {
        entity_id: String::from("ent-42"),
        library_id: String::from("lib-99"),
    };
    let err_ref: &dyn std::error::Error = &refusal;
    let rendered = err_ref.to_string();
    assert!(rendered.contains("ent-42"));
    assert!(rendered.contains("lib-99"));
    assert!(rendered.contains("not attached"));
}
