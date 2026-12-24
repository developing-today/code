#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
    StateWriteRefusal,
};

#[test]
fn library_version_parses_semver_and_rejects_malformed_strings() {
    let v = LibraryVersion::parse("1.2.3").expect("valid semver");
    assert_eq!(v.major, 1);
    assert_eq!(v.minor, 2);
    assert_eq!(v.patch, 3);
    assert_eq!(v.to_string(), "1.2.3");

    // Missing components now zero-pad: "1.2" parses as 1.2.0.
    assert_eq!(LibraryVersion::parse("1.2").unwrap().to_string(), "1.2.0");
    assert!(LibraryVersion::parse("not-a-version").is_err());
}

#[test]
fn attach_enforces_entity_existence_and_capability_widening() {
    let ceiling = BTreeSet::from(["time.now".to_owned()]);
    let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());

    let offer = LibraryOffer {
        library_id: "lib-a".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: BTreeSet::from(["net.out".to_owned()]),
        declares_migration: false,
    };
    assert_eq!(
        reg.attach("owner", "ent-1", offer.clone()),
        Err(AttachRefusal::UnknownEntity)
    );

    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "widget".to_owned(),
        owner: "owner".to_owned(),
        held_caps: BTreeSet::from(["time.now".to_owned()]),
    });
    assert!(matches!(
        reg.attach("owner", "ent-1", offer),
        Err(AttachRefusal::CapabilityWidening { .. })
    ));
}

#[test]
fn attached_library_becomes_visible_at_tick_and_stores_state() {
    let ceiling = BTreeSet::from(["time.now".to_owned()]);
    let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "ent-2".to_owned(),
        class: "widget".to_owned(),
        owner: "owner".to_owned(),
        held_caps: BTreeSet::from(["time.now".to_owned()]),
    });
    assert_eq!(
        reg.put_state("ent-2", "lib-pure", vec![1, 2, 3]),
        Err(StateWriteRefusal::NotAttached)
    );

    let offer = LibraryOffer {
        library_id: "lib-pure".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: BTreeSet::new(),
        declares_migration: false,
    };
    reg.attach("owner", "ent-2", offer).unwrap();
    let snap = reg.begin_tick();
    assert!(snap.is_attached("ent-2", "lib-pure"));

    reg.put_state("ent-2", "lib-pure", vec![9, 8]).unwrap();
    assert_eq!(
        reg.get_state("ent-2", "lib-pure"),
        Some([9u8, 8u8].as_slice())
    );
}
