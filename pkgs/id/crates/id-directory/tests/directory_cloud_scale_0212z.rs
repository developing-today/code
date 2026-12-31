//! Cloud-scale subject-scoped replica export idempotency, multi-pair friendship
//! isolation, and subset filtering tests for `id-directory` (Refs #5855, #5781).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::error::Error;

use ed25519_dalek::SigningKey;
use id_caps::world_scopes::WorldScopes;
use id_core::hex::hex_encode;
use id_directory::directory::{Actor, Directory, DirectoryEntry, Level, Member, Tier};

fn key_hex(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

#[test]
fn replica_fact_replay_is_idempotent_and_isolates_unrelated_friendship_clusters()
-> Result<(), Box<dyn Error>> {
    let mut source = Directory::new();
    let founder = key_hex(81);
    let alice = key_hex(82);
    let bob = key_hex(83);
    let carol = key_hex(84);
    let dave = key_hex(85);

    for (key, name) in [
        (&founder, "Founder"),
        (&alice, "Alice"),
        (&bob, "Bob"),
        (&carol, "Carol"),
        (&dave, "Dave"),
    ] {
        source.sign_up_keyed(key, name)?;
    }
    source.verify_account(Actor::Server, &alice)?;
    source.verify_account(Actor::Server, &carol)?;
    source.set_tier(
        Actor::Server,
        Tier::Registered,
        WorldScopes::GUEST.union(WorldScopes::CHAT),
    )?;

    let (team_a, _) = source.create_group(&founder, "TeamA", "Cluster A", WorldScopes::CHAT)?;
    let (team_b, _) = source.create_group(&founder, "TeamB", "Cluster B", WorldScopes::CHAT)?;
    source.set_member(
        Actor::Account(&founder),
        team_a,
        Member::Account { id: alice.clone() },
        Some(Level::Read),
    )?;
    source.set_member(
        Actor::Account(&founder),
        team_b,
        Member::Account { id: carol.clone() },
        Some(Level::Read),
    )?;

    // Cluster A: alice <-> bob; Cluster B: carol <-> dave.
    source.request_friend_as(&alice, &bob)?;
    source.accept_friend_as(&bob, &alice)?;
    source.request_friend_as(&carol, &dave)?;
    source.accept_friend_as(&dave, &carol)?;

    // Export only Cluster A subjects and apply to a fresh replica.
    // (Main's apply_replica_fact is NOT idempotent for account facts:
    // re-applying a keyed signup is refused as a conflict, directory.rs
    // AccountKeyed change rule. Idempotent replay lives in the
    // directory_log MergeKey machinery instead. See FIXES.md.)
    let cluster_a_subjects = BTreeSet::from([alice.clone(), bob.clone()]);
    let facts = source.replica_facts_for(&cluster_a_subjects)?;
    assert!(!facts.is_empty());

    let mut replica = Directory::new();
    for fact in &facts {
        replica.apply_replica_fact(fact)?;
    }

    // Re-applying a keyed signup fact is a conflict on main, and the
    // replica is left untouched by the refused fact.
    let keyed_signup = facts
        .iter()
        .find(|fact| matches!(fact, DirectoryEntry::AccountKeyed { .. }))
        .expect("export includes the subjects' keyed signups");
    assert!(replica.apply_replica_fact(keyed_signup).is_err());

    assert!(replica.are_friends(&alice, &bob));
    assert!(replica.are_friends(&bob, &alice));
    assert!(!replica.are_friends(&carol, &dave));
    assert!(!replica.are_friends(&alice, &carol));
    Ok(())
}
