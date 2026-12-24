#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
};

#[test]
fn attach_detach_tick_boundary_and_state_isolation() {
    let v1 = LibraryVersion::parse("1.2.3").unwrap();
    assert_eq!(v1.to_string(), "1.2.3");
    assert!(LibraryVersion::parse("not-semver").is_err());

    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("owner".to_owned(), BTreeSet::from(["npc".to_owned()]));

    let mut reg = AttachmentRegistry::new(BTreeSet::from(["time.now".to_owned()]), attach_capable);
    reg.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "npc".to_owned(),
        owner: "owner".to_owned(),
        held_caps: BTreeSet::from(["time.now".to_owned()]),
    });

    let widening = LibraryOffer {
        library_id: "net-lib".to_owned(),
        version: v1.clone(),
        requirements: BTreeSet::from(["http.fetch".to_owned()]),
        declares_migration: false,
    };
    assert!(matches!(
        reg.attach("owner", "ent-1", widening),
        Err(AttachRefusal::CapabilityWidening { .. })
    ));

    let offer = LibraryOffer {
        library_id: "clock-lib".to_owned(),
        version: v1,
        requirements: BTreeSet::from(["time.now".to_owned()]),
        declares_migration: false,
    };
    reg.attach("owner", "ent-1", offer).unwrap();
    // Staged until begin_tick.
    assert!(reg.attachment("ent-1", "clock-lib").is_none());

    let snap = reg.begin_tick();
    assert!(snap.is_attached("ent-1", "clock-lib"));
    reg.put_state("ent-1", "clock-lib", b"hello".to_vec())
        .unwrap();
    assert_eq!(
        reg.get_state("ent-1", "clock-lib"),
        Some(b"hello".as_slice())
    );

    reg.detach("owner", "ent-1", "clock-lib").unwrap();
    let snap2 = reg.begin_tick();
    assert!(!snap2.is_attached("ent-1", "clock-lib"));
    assert_eq!(reg.inert_entries("ent-1", "clock-lib", 1).len(), 1);
    let dropped = reg.drop_inert("owner", "ent-1", "clock-lib", 1).unwrap();
    assert_eq!(dropped, 1);
}
