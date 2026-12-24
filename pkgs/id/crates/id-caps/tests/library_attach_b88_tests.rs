#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, DetachRefusal, EntityRecord, LibraryOffer, LibraryVersion,
};

#[test]
fn library_version_parse_display_and_ordering() {
    let v1 = LibraryVersion::parse("1.0.0").unwrap();
    let v1_1 = LibraryVersion::parse("1.1.0").unwrap();
    let v2 = LibraryVersion::parse("2.0.0").unwrap();

    assert_eq!(v1.to_string(), "1.0.0");
    assert!(v1 < v1_1);
    assert!(v1_1 < v2);
    // Missing components now zero-pad: "1.0" parses as 1.0.0.
    assert_eq!(LibraryVersion::parse("1.0").unwrap(), v1);
    assert!(LibraryVersion::parse("abc").is_err());
}

#[test]
fn attachment_registry_stages_and_activates_on_tick() {
    let ceiling = BTreeSet::from(["time.now".to_owned(), "records.read".to_owned()]);
    let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "actor".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::from(["time.now".to_owned()]),
    });

    let offer = LibraryOffer {
        library_id: "blake3:lib1".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: BTreeSet::from(["time.now".to_owned()]),
        declares_migration: false,
    };
    reg.attach("alice", "ent-1", offer).unwrap();
    assert!(reg.attachment("ent-1", "blake3:lib1").is_none());

    let snap = reg.begin_tick();
    assert!(snap.is_attached("ent-1", "blake3:lib1"));
    assert!(reg.attachment("ent-1", "blake3:lib1").is_some());
}

#[test]
fn attachment_registry_refuses_unknown_entity_and_unauthorized_actor() {
    let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
    let offer = LibraryOffer {
        library_id: "blake3:lib1".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: BTreeSet::new(),
        declares_migration: false,
    };
    assert!(matches!(
        reg.attach("alice", "missing", offer.clone()),
        Err(AttachRefusal::UnknownEntity)
    ));

    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "actor".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::new(),
    });
    assert!(matches!(
        reg.attach("mallory", "ent-1", offer),
        Err(AttachRefusal::NotAuthorized { .. })
    ));
}

#[test]
fn attachment_registry_detach_refuses_unattached_and_succeeds_after_tick() {
    let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "actor".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::new(),
    });
    assert!(matches!(
        reg.detach("alice", "ent-1", "blake3:missing"),
        Err(DetachRefusal::NotAttached)
    ));

    let offer = LibraryOffer {
        library_id: "blake3:lib1".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: BTreeSet::new(),
        declares_migration: false,
    };
    reg.attach("alice", "ent-1", offer).unwrap();
    reg.begin_tick();
    reg.detach("alice", "ent-1", "blake3:lib1").unwrap();
    let snap = reg.begin_tick();
    assert!(!snap.is_attached("ent-1", "blake3:lib1"));
}
