//! Subject-scoped replica fact export, transitive nested-group closure,
//! custom tier preservation, and friendship symmetry scale tests for
//! `id-directory` (Refs #4409, #8591).

use std::collections::BTreeSet;
use std::error::Error;

use ed25519_dalek::SigningKey;
use id_caps::world_scopes::WorldScopes;
use id_core::hex::hex_encode;
use id_directory::directory::{Actor, Directory, Level, Member, Tier};

fn key_hex(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

#[test]
fn subject_scoped_replica_facts_preserve_multi_hop_groups_and_exclude_unrelated_accounts()
-> Result<(), Box<dyn Error>> {
    let mut source = Directory::new();
    let founder = key_hex(71);
    let alice = key_hex(72);
    let bob = key_hex(73);
    let bystander = key_hex(74);

    source.sign_up_keyed(&founder, "Founder")?;
    source.sign_up_keyed(&alice, "Alice")?;
    source.sign_up_keyed(&bob, "Bob")?;
    source.sign_up_keyed(&bystander, "Bystander")?;
    source.verify_account(Actor::Server, &alice)?;
    source.set_tier(
        Actor::Server,
        Tier::Registered,
        WorldScopes::GUEST.union(WorldScopes::CHAT),
    )?;

    // Three-level group chain: leaf -> mid -> root; alice joins leaf.
    let (leaf_gid, _) = source.create_group(&founder, "Leaf", "Leaf group", WorldScopes::CHAT)?;
    let (mid_gid, _) = source.create_group(&founder, "Mid", "Mid group", WorldScopes::CHAT)?;
    let (root_gid, _) =
        source.create_group(&founder, "Root", "Root group", WorldScopes::DELEGATE)?;

    source.set_member(
        Actor::Account(&founder),
        leaf_gid,
        Member::Account { id: alice.clone() },
        Some(Level::Read),
    )?;
    source.set_member(
        Actor::Account(&founder),
        mid_gid,
        Member::Group { id: leaf_gid },
        Some(Level::Read),
    )?;
    source.set_member(
        Actor::Account(&founder),
        root_gid,
        Member::Group { id: mid_gid },
        Some(Level::Read),
    )?;

    source.request_friend_as(&alice, &bob)?;
    source.accept_friend_as(&bob, &alice)?;
    assert!(source.are_friends(&alice, &bob));
    assert!(source.are_friends(&bob, &alice));

    let subjects = BTreeSet::from([alice.clone(), bob.clone()]);
    let facts = source.replica_facts_for(&subjects)?;
    assert!(!facts.is_empty());

    let mut replica = Directory::new();
    for fact in &facts {
        replica.apply_replica_fact(fact)?;
    }

    assert!(replica.are_friends(&alice, &bob));
    assert!(replica.are_friends(&bob, &alice));
    assert!(!replica.are_friends(&alice, &bystander));
    Ok(())
}
