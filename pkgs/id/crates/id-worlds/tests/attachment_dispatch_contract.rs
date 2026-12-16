#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};

fn caps(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn staged_attach_and_detach_take_effect_on_begin_tick() {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("npc".to_owned(), caps(&["author-1"]));
    let mut dispatch =
        AttachmentDispatch::new(caps(&["chat.say", "records.read"]), attach_capable);
    dispatch.register_entity(EntityRecord {
        entity_id: "e1".to_owned(),
        class: "npc".to_owned(),
        owner: "owner-1".to_owned(),
        held_caps: caps(&["chat.say", "records.read"]),
    });

    let offer = LibraryOffer {
        library_id: "lib-1".to_owned(),
        version: LibraryVersion::parse("1.0.0").unwrap(),
        requirements: caps(&["chat.say"]),
        declares_migration: false,
    };

    dispatch.attach("owner-1", "e1", offer).unwrap();
    assert!(!dispatch.is_attached("e1", "lib-1"));
    assert!(matches!(
        dispatch.resolve_invocation("e1", "lib-1"),
        Err(InvocationRefusal::NotAttached { .. })
    ));

    dispatch.begin_tick();
    assert!(dispatch.is_attached("e1", "lib-1"));
    assert!(dispatch.resolve_invocation("e1", "lib-1").is_ok());

    dispatch.detach("owner-1", "e1", "lib-1").unwrap();
    assert!(dispatch.is_attached("e1", "lib-1"));
    dispatch.begin_tick();
    assert!(!dispatch.is_attached("e1", "lib-1"));
}
