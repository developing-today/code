#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, DetachRefusal, EntityRecord, LibraryOffer, LibraryVersion,
};

fn offer(id: &str, version: &str, reqs: &[&str]) -> LibraryOffer {
    LibraryOffer {
        library_id: id.to_owned(),
        version: LibraryVersion::parse(version).unwrap(),
        requirements: reqs.iter().map(|s| (*s).to_owned()).collect(),
        declares_migration: false,
    }
}

#[test]
fn library_version_parses_semver_and_rejects_malformed() {
    let v = LibraryVersion::parse("2.4.9").unwrap();
    assert_eq!((v.major, v.minor, v.patch), (2, 4, 9));
    assert_eq!(v.to_string(), "2.4.9");
    // Missing components now zero-pad: "2.4" parses as 2.4.0.
    assert_eq!(LibraryVersion::parse("2.4").unwrap().to_string(), "2.4.0");
    assert!(LibraryVersion::parse("a.b.c").is_err());
}

#[test]
fn attach_enforces_owner_authorization_and_capability_intersection() {
    let ceiling = BTreeSet::from(["time.now".to_owned()]);
    let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "npc".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
    });

    assert_eq!(
        reg.attach("bob", "ent-1", offer("lib-a", "1.0.0", &["time.now"]))
            .unwrap_err(),
        AttachRefusal::NotAuthorized {
            actor: "bob".to_owned()
        }
    );
    assert!(matches!(
        reg.attach("alice", "ent-1", offer("lib-b", "1.0.0", &["http.fetch"]))
            .unwrap_err(),
        AttachRefusal::CapabilityWidening { .. }
    ));
}

#[test]
fn staged_attach_and_detach_become_visible_on_begin_tick() {
    let ceiling = BTreeSet::from(["time.now".to_owned()]);
    let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "npc".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::from(["time.now".to_owned()]),
    });

    reg.attach("alice", "ent-1", offer("lib-a", "1.0.0", &["time.now"]))
        .unwrap();
    let snap = reg.begin_tick();
    assert!(snap.is_attached("ent-1", "lib-a"));
    assert_eq!(
        snap.resolve("ent-1", "lib-a").unwrap().version,
        LibraryVersion::parse("1.0.0").unwrap()
    );

    reg.detach("alice", "ent-1", "lib-a").unwrap();
    assert_eq!(
        reg.detach("alice", "ent-1", "lib-a").unwrap_err(),
        DetachRefusal::NotAttached
    );
    let snap2 = reg.begin_tick();
    assert!(!snap2.is_attached("ent-1", "lib-a"));
}
