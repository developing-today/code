#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
};

#[test]
fn library_version_parse_and_reject_invalid() {
    let v = LibraryVersion::parse("2.3.4").unwrap();
    assert_eq!(v.major, 2);
    assert_eq!(v.minor, 3);
    assert_eq!(v.patch, 4);

    let short = LibraryVersion::parse("1.2").unwrap();
    assert_eq!(short.major, 1);
    assert_eq!(short.minor, 2);
    assert_eq!(short.patch, 0);

    assert!(LibraryVersion::parse("abc").is_err());
    assert!(LibraryVersion::parse("").is_err());
}

#[test]
fn registry_stages_attach_and_commits_on_begin_tick() {
    let ceiling = BTreeSet::from(["Screen".to_owned()]);
    let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "widget".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::from(["Screen".to_owned()]),
    });

    let offer = LibraryOffer {
        library_id: "lib-hash-1".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: BTreeSet::from(["Screen".to_owned()]),
        declares_migration: false,
    };
    reg.attach("alice", "ent-1", offer.clone()).unwrap();
    assert!(reg.attachment("ent-1", "lib-hash-1").is_none());

    let snap = reg.begin_tick();
    assert!(snap.is_attached("ent-1", "lib-hash-1"));
    assert_eq!(
        snap.resolve("ent-1", "lib-hash-1").unwrap().version,
        LibraryVersion::parse("1.0.0").unwrap()
    );
}

#[test]
fn registry_refuses_attach_from_unauthorized_actor() {
    let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "ent-2".to_owned(),
        class: "widget".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::new(),
    });
    let offer = LibraryOffer {
        library_id: "lib-hash-2".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: BTreeSet::new(),
        declares_migration: false,
    };
    assert!(reg.attach("mallory", "ent-2", offer.clone()).is_err());
}
