#![allow(clippy::unwrap_used, clippy::expect_used)]

// ABI scope: host-side native Rust integration test exercising
// `id_worlds::attachment_dispatch` and `id_caps::library_attach` in-process.
// Does not export or invoke Wasm32 guest `plaza_*` (`../../../examples/roc-world/ABI.md`),
// browser Wasm32 `web_*` (`../../../examples/roc-web-wasm/ABI.md`), or native
// `x64musl` stdio (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};

#[test]
fn stages_attach_and_detach_until_next_tick_boundary() {
    let ceiling = BTreeSet::from(["chat.say".to_owned()]);
    let mut dispatch = AttachmentDispatch::new(ceiling, BTreeMap::new());
    dispatch.register_entity(EntityRecord {
        entity_id: "ent-1".to_owned(),
        class: "npc".to_owned(),
        owner: "alice".to_owned(),
        held_caps: BTreeSet::from(["chat.say".to_owned()]),
    });

    let offer = LibraryOffer {
        library_id: "lib-greeter".to_owned(),
        version: LibraryVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
        requirements: BTreeSet::from(["chat.say".to_owned()]),
        declares_migration: false,
    };
    dispatch.attach("alice", "ent-1", offer).unwrap();

    // Before begin_tick(), the staged attachment is not yet active in the snapshot.
    assert!(!dispatch.is_attached("ent-1", "lib-greeter"));
    assert!(matches!(
        dispatch.resolve_invocation("ent-1", "lib-greeter"),
        Err(InvocationRefusal::NotAttached { .. })
    ));

    dispatch.begin_tick();
    assert!(dispatch.is_attached("ent-1", "lib-greeter"));
    let active = dispatch.resolve_invocation("ent-1", "lib-greeter").unwrap();
    assert_eq!(active.version.major, 1);

    // Mid-tick detach does not disrupt the current tick's snapshot.
    dispatch.detach("alice", "ent-1", "lib-greeter").unwrap();
    assert!(dispatch.resolve("ent-1", "lib-greeter").is_some());

    dispatch.begin_tick();
    assert!(!dispatch.is_attached("ent-1", "lib-greeter"));
}
