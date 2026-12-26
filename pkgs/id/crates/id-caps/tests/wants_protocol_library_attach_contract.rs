//! Contract tests pinning `id_caps::library_attach` against `WANTS_PROTOCOL.md`
//! drift (#20792, #20785, #28216, #12640).
//!
//! `pkgs/id/crates/id-caps/src/library_attach.rs` implements the pure runtime
//! feature-object attachment registry: fail-closed version parsing, manifest
//! offer extraction, tick-boundary staging and `TickSnapshot` isolation,
//! intersection-only capability composition, and namespaced live/inert state
//! transitions across detach, minor/patch/major version changes, and owner
//! adopt/drop decisions. `WANTS_PROTOCOL.md` currently contains zero references
//! to this module; this standalone, file-disjoint integration suite pins its
//! public contract.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, DetachRefusal, EntityRecord, InertReason, LibraryOffer,
    LibraryVersion, StateDecisionRefusal, StateWriteRefusal, VersionParseError,
};
use id_caps::library_manifest::LibraryManifest;

fn caps(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn make_registry() -> AttachmentRegistry {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("avatar".to_owned(), caps(&["author-a"]));
    let mut registry = AttachmentRegistry::new(
        caps(&["chat.say", "records.read", "world.clock"]),
        attach_capable,
    );
    registry.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "avatar".to_owned(),
        owner: "owner-1".to_owned(),
        held_caps: caps(&["chat.say", "records.read", "records.write"]),
    });
    registry
}

fn make_offer(
    version: &str,
    requirements: &[&str],
    declares_migration: bool,
) -> Result<LibraryOffer, String> {
    let parsed = LibraryVersion::parse(version).map_err(|err| err.to_string())?;
    Ok(LibraryOffer {
        library_id: "blake3:lib-alpha".to_owned(),
        version: parsed,
        requirements: caps(requirements),
        declares_migration,
    })
}

#[test]
fn library_version_parse_display_ordering_and_fail_closed_errors() -> Result<(), String> {
    let v1 = LibraryVersion::parse("1").map_err(|err| err.to_string())?;
    assert_eq!(
        v1,
        LibraryVersion {
            major: 1,
            minor: 0,
            patch: 0,
        }
    );
    assert_eq!(v1.to_string(), "1.0.0");

    let v1_2 = LibraryVersion::parse("1.2").map_err(|err| err.to_string())?;
    assert_eq!(v1_2.to_string(), "1.2.0");

    let v1_2_3 = LibraryVersion::parse("1.2.3").map_err(|err| err.to_string())?;
    assert_eq!(v1_2_3.to_string(), "1.2.3");
    assert!(v1 < v1_2 && v1_2 < v1_2_3);

    for bad in ["", "v1.0.0", "1.2.3.4", "1..0", "1.a.0", "-1.0.0", "1.0."] {
        match LibraryVersion::parse(bad) {
            Err(err) => {
                assert_eq!(
                    err,
                    VersionParseError {
                        text: bad.to_owned(),
                    }
                );
                assert!(err.to_string().contains(bad));
            }
            Ok(parsed) => {
                return Err(format!(
                    "invalid version {bad:?} unexpectedly parsed as {parsed}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn library_offer_from_manifest_pins_hash_identity_requirements_and_migration() -> Result<(), String>
{
    let text = r#"
library "clock-widget" version="2.1.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:clock-v21"
    license "MIT"
    platform {
        requires "chat.say"
        requires "records.read"
    }
    migrate from="2.0.0"
}
"#;
    let manifest = LibraryManifest::parse(text).map_err(|err| err.to_string())?;
    let offer = LibraryOffer::from_manifest(&manifest).map_err(|err| err.to_string())?;
    assert_eq!(offer.library_id, "blake3:clock-v21");
    assert_eq!(offer.version.to_string(), "2.1.0");
    assert_eq!(offer.requirements, caps(&["chat.say", "records.read"]));
    assert!(offer.declares_migration);

    let without_mig = text.replace("    migrate from=\"2.0.0\"\n", "");
    let bare_manifest = LibraryManifest::parse(&without_mig).map_err(|err| err.to_string())?;
    let bare_offer = LibraryOffer::from_manifest(&bare_manifest).map_err(|err| err.to_string())?;
    assert!(!bare_offer.declares_migration);

    let bad_mig = text.replace("2.0.0", "two-zero");
    let bad_manifest = LibraryManifest::parse(&bad_mig).map_err(|err| err.to_string())?;
    assert!(LibraryOffer::from_manifest(&bad_manifest).is_err());
    Ok(())
}

#[test]
fn attach_enforces_authorization_and_exhaustive_intersection_check() -> Result<(), String> {
    let mut registry = make_registry();

    // Unknown entity fails closed.
    let unknown = registry.attach("owner-1", "missing", make_offer("1.0.0", &[], false)?);
    assert_eq!(unknown, Err(AttachRefusal::UnknownEntity));
    if let Err(err) = unknown {
        assert!(!err.to_string().is_empty());
    }

    // Unauthorized actor fails closed.
    let unauth = registry.attach(
        "stranger",
        "ent-1",
        make_offer("1.0.0", &["chat.say"], false)?,
    );
    assert_eq!(
        unauth,
        Err(AttachRefusal::NotAuthorized {
            actor: "stranger".to_owned(),
        })
    );
    if let Err(err) = unauth {
        assert!(err.to_string().contains("stranger"));
    }

    // Widening outside (entity held ∩ world ceiling) names every offending cap:
    // `records.write` is above ceiling; `world.clock` is not held by entity; `net.fetch` is neither.
    let widening = registry.attach(
        "owner-1",
        "ent-1",
        make_offer(
            "1.0.0",
            &["chat.say", "records.write", "world.clock", "net.fetch"],
            false,
        )?,
    );
    assert_eq!(
        widening,
        Err(AttachRefusal::CapabilityWidening {
            widening: caps(&["net.fetch", "records.write", "world.clock"]),
        })
    );
    if let Err(err) = widening {
        let msg = err.to_string();
        assert!(msg.contains("net.fetch"));
        assert!(msg.contains("records.write"));
        assert!(msg.contains("world.clock"));
    }

    // Refused attaches stage nothing.
    let snap = registry.begin_tick();
    assert!(!snap.is_attached("ent-1", "blake3:lib-alpha"));

    // Attach-capable author for the entity's class is authorized within the intersection.
    registry
        .attach(
            "author-a",
            "ent-1",
            make_offer("1.0.0", &["chat.say", "records.read"], false)?,
        )
        .map_err(|err| err.to_string())?;

    // Duplicate attach at the same projected version is refused.
    let dup = registry.attach(
        "owner-1",
        "ent-1",
        make_offer("1.0.0", &["chat.say"], false)?,
    );
    assert_eq!(
        dup,
        Err(AttachRefusal::AlreadyAttached {
            version: LibraryVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
        })
    );
    if let Err(err) = dup {
        assert!(err.to_string().contains("1.0.0"));
    }
    Ok(())
}

#[test]
fn tick_boundary_isolates_in_flight_snapshots_and_honours_staged_detach() -> Result<(), String> {
    let mut registry = make_registry();

    // Detach refusals: unknown entity, unauthorized actor, and not attached.
    assert_eq!(
        registry.detach("owner-1", "missing", "blake3:lib-alpha"),
        Err(DetachRefusal::UnknownEntity)
    );
    assert_eq!(
        registry.detach("stranger", "ent-1", "blake3:lib-alpha"),
        Err(DetachRefusal::NotAuthorized {
            actor: "stranger".to_owned(),
        })
    );
    assert_eq!(
        registry.detach("owner-1", "ent-1", "blake3:lib-alpha"),
        Err(DetachRefusal::NotAttached)
    );

    let tick0 = registry.begin_tick();
    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("1.0.0", &["chat.say"], false)?,
        )
        .map_err(|err| err.to_string())?;
    // Invisible in prior snapshot and pre-boundary attachment().
    assert!(!tick0.is_attached("ent-1", "blake3:lib-alpha"));
    assert!(registry.attachment("ent-1", "blake3:lib-alpha").is_none());

    let tick1 = registry.begin_tick();
    let active = tick1
        .resolve("ent-1", "blake3:lib-alpha")
        .ok_or_else(|| "expected active attachment in tick1".to_owned())?;
    assert_eq!(active.version.to_string(), "1.0.0");
    assert_eq!(active.requirements, caps(&["chat.say"]));

    // Stage detach mid-tick: tick1 snapshot remains intact until next boundary.
    registry
        .detach("author-a", "ent-1", "blake3:lib-alpha")
        .map_err(|err| err.to_string())?;
    assert!(tick1.is_attached("ent-1", "blake3:lib-alpha"));
    assert!(registry.attachment("ent-1", "blake3:lib-alpha").is_some());

    let tick2 = registry.begin_tick();
    assert!(tick1.is_attached("ent-1", "blake3:lib-alpha"));
    assert!(!tick2.is_attached("ent-1", "blake3:lib-alpha"));
    assert!(registry.attachment("ent-1", "blake3:lib-alpha").is_none());
    Ok(())
}

#[test]
fn state_lifecycle_across_detach_patch_minor_and_major_upgrades() -> Result<(), String> {
    let mut registry = make_registry();

    // Writing state without an active attachment fails closed.
    let write_refusal = registry.put_state("ent-1", "blake3:lib-alpha", b"init".to_vec());
    assert_eq!(write_refusal, Err(StateWriteRefusal::NotAttached));
    if let Err(err) = write_refusal {
        assert!(!err.to_string().is_empty());
    }

    // Attach v1.0.0 and write live state.
    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("1.0.0", &["chat.say"], false)?,
        )
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();
    registry
        .put_state("ent-1", "blake3:lib-alpha", b"state-v1".to_vec())
        .map_err(|err| err.to_string())?;
    assert_eq!(
        registry.get_state("ent-1", "blake3:lib-alpha"),
        Some(b"state-v1".as_slice())
    );

    // Patch upgrade (1.0.0 -> 1.0.1) preserves live state with zero inert entries.
    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("1.0.1", &["chat.say"], false)?,
        )
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();
    assert_eq!(
        registry.get_state("ent-1", "blake3:lib-alpha"),
        Some(b"state-v1".as_slice())
    );
    assert!(
        registry
            .inert_entries("ent-1", "blake3:lib-alpha", 1)
            .is_empty()
    );

    // Minor upgrade WITH declared migration (1.0.1 -> 1.1.0) carries state live.
    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("1.1.0", &["chat.say"], true)?,
        )
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();
    assert_eq!(
        registry.get_state("ent-1", "blake3:lib-alpha"),
        Some(b"state-v1".as_slice())
    );

    // Minor upgrade WITHOUT migration (1.1.0 -> 1.2.0) moves state to inert + flagged.
    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("1.2.0", &["chat.say"], false)?,
        )
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();
    assert_eq!(registry.get_state("ent-1", "blake3:lib-alpha"), None);
    let inert_v1 = registry.inert_entries("ent-1", "blake3:lib-alpha", 1);
    assert_eq!(inert_v1.len(), 1);
    assert_eq!(inert_v1[0].reason, InertReason::MinorUpgradeNoMigration);
    assert!(inert_v1[0].flagged());
    assert_eq!(inert_v1[0].bytes, b"state-v1");

    // Write new live state on v1.2.0, detach -> InertReason::Detached, reattach revives it.
    registry
        .put_state("ent-1", "blake3:lib-alpha", b"state-v12".to_vec())
        .map_err(|err| err.to_string())?;
    registry
        .detach("owner-1", "ent-1", "blake3:lib-alpha")
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();
    assert_eq!(registry.get_state("ent-1", "blake3:lib-alpha"), None);
    let inert_after_detach = registry.inert_entries("ent-1", "blake3:lib-alpha", 1);
    assert_eq!(inert_after_detach.len(), 2);
    assert_eq!(inert_after_detach[1].reason, InertReason::Detached);
    assert!(!inert_after_detach[1].flagged());

    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("1.2.0", &["chat.say"], false)?,
        )
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();
    assert_eq!(
        registry.get_state("ent-1", "blake3:lib-alpha"),
        Some(b"state-v12".as_slice())
    );
    Ok(())
}

#[test]
fn major_upgrade_parking_adopt_drop_and_all_state_decision_refusals() -> Result<(), String> {
    let mut registry = make_registry();

    // Attach v1.0.0, write state, upgrade to v2.0.0 -> parks v1 state under MajorParked.
    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("1.0.0", &["chat.say"], false)?,
        )
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();
    registry
        .put_state("ent-1", "blake3:lib-alpha", b"parked-v1".to_vec())
        .map_err(|err| err.to_string())?;
    registry
        .attach(
            "owner-1",
            "ent-1",
            make_offer("2.0.0", &["chat.say"], false)?,
        )
        .map_err(|err| err.to_string())?;
    let _ = registry.begin_tick();

    assert_eq!(registry.get_state("ent-1", "blake3:lib-alpha"), None);
    let parked = registry.inert_entries("ent-1", "blake3:lib-alpha", 1);
    assert_eq!(parked.len(), 1);
    assert_eq!(parked[0].reason, InertReason::MajorParked);
    assert!(!parked[0].flagged());

    // UnknownEntity and NotOwner refusals on adopt_parked and drop_inert.
    assert_eq!(
        registry.adopt_parked("owner-1", "missing", "blake3:lib-alpha", 1),
        Err(StateDecisionRefusal::UnknownEntity)
    );
    assert_eq!(
        registry.adopt_parked("author-a", "ent-1", "blake3:lib-alpha", 1),
        Err(StateDecisionRefusal::NotOwner {
            actor: "author-a".to_owned(),
        })
    );
    assert_eq!(
        registry.drop_inert("author-a", "ent-1", "blake3:lib-alpha", 1),
        Err(StateDecisionRefusal::NotOwner {
            actor: "author-a".to_owned(),
        })
    );
    // Same-major adoption is refused with NotAttached.
    assert_eq!(
        registry.adopt_parked("owner-1", "ent-1", "blake3:lib-alpha", 2),
        Err(StateDecisionRefusal::NotAttached)
    );
    // Missing parked generation is refused with NoParkedState.
    assert_eq!(
        registry.adopt_parked("owner-1", "ent-1", "blake3:lib-alpha", 99),
        Err(StateDecisionRefusal::NoParkedState)
    );

    // Writing live state on v2 causes adopt_parked to refuse with LiveStatePresent.
    registry
        .put_state("ent-1", "blake3:lib-alpha", b"live-v2".to_vec())
        .map_err(|err| err.to_string())?;
    let live_err = registry.adopt_parked("owner-1", "ent-1", "blake3:lib-alpha", 1);
    assert_eq!(live_err, Err(StateDecisionRefusal::LiveStatePresent));
    if let Err(err) = live_err {
        assert!(!err.to_string().is_empty());
    }

    // Owner explicitly drops parked v1 state; live v2 state remains untouched.
    let dropped = registry
        .drop_inert("owner-1", "ent-1", "blake3:lib-alpha", 1)
        .map_err(|err| err.to_string())?;
    assert_eq!(dropped, 1);
    assert!(
        registry
            .inert_entries("ent-1", "blake3:lib-alpha", 1)
            .is_empty()
    );
    assert_eq!(
        registry.get_state("ent-1", "blake3:lib-alpha"),
        Some(b"live-v2".as_slice())
    );
    Ok(())
}
