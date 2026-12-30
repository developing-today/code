#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::world_scopes::WorldScopes;
use id_core::hex::hex_encode;
use id_directory::directory::{Actor, Directory};

fn key_hex(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

#[test]
fn replica_facts_export_and_apply_to_fresh_directory() {
    let mut source = Directory::new();
    let alice = key_hex(120);
    let bob = key_hex(121);
    source.sign_up_keyed(&alice, "Alice").unwrap();
    source.sign_up_keyed(&bob, "Bob").unwrap();
    source.verify_account(Actor::Server, &alice).unwrap();
    let (gid, _) = source
        .create_group(&alice, "Team", "Desc", WorldScopes::CHAT)
        .unwrap();

    let mut subjects = BTreeSet::new();
    subjects.insert(alice.clone());
    let facts = source.replica_facts_for(&subjects).unwrap();
    assert!(!facts.is_empty());

    let mut replica = Directory::new();
    for fact in &facts {
        replica.apply_replica_fact(fact).unwrap();
    }
    assert!(replica.account(&alice).is_some());
    assert!(replica.is_verified(&alice));
    assert!(replica.group(gid).is_some());
    assert!(replica.account(&bob).is_none());
}
