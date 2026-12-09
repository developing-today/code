#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::world_caps::{CapabilityBounds, WorldScopes};
use id_worlds::world::{JournalEntry, WorldCore, WorldLimits};

#[test]
fn world_core_restores_from_created_entry_and_binds_author_key() {
    let restored = WorldCore::restore(
        "world-restore",
        WorldLimits::default(),
        vec![JournalEntry::Created {
            version: 1,
            world_id: "world-restore".to_owned(),
        }],
    )
    .unwrap();
    let mut core = restored.core;
    assert_eq!(core.world_id(), "world-restore");
    assert_eq!(core.current_sequence(), 0);
    assert!(core.signed_moves().is_empty());

    let (p, tok) = core
        .issue_capability("player", WorldScopes::ALL, CapabilityBounds::default())
        .unwrap();
    let key = SigningKey::from_bytes(&[91_u8; 32]);
    let bound_id = core
        .bind_author_key(&tok, key.verifying_key().to_bytes())
        .unwrap();
    assert_eq!(bound_id, p.id);
    // Unsigned input must be refused once an author key is bound.
    assert!(core.input(&tok, b"unsigned-move").is_err());
}
