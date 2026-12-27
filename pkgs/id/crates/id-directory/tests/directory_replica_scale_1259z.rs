//! Replica fact export scaling, nested-group membership closure, non-default
//! tier preservation, and non-contiguous group fail-closed tests for
//! `id-directory` (Refs #4409, Refs #8591).

use std::collections::BTreeSet;
use std::error::Error;

use ed25519_dalek::SigningKey;
use id_caps::world_scopes::WorldScopes;
use id_core::hex::hex_encode;
use id_directory::directory::{Actor, Directory, Level, Member, Tier};

fn account_key_hex(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

#[test]
fn replica_facts_preserve_nested_group_ceilings_friendships_and_custom_tiers()
-> Result<(), Box<dyn Error>> {
    let mut source = Directory::new();
    let founder = account_key_hex(10);
    let member = account_key_hex(11);
    let friend = account_key_hex(12);
    let unrelated = account_key_hex(13);

    source.sign_up_keyed(&founder, "Founder")?;
    source.sign_up_keyed(&member, "Member")?;
    source.sign_up_keyed(&friend, "Friend")?;
    source.sign_up_keyed(&unrelated, "Unrelated")?;
    source.verify_account(Actor::Server, &member)?;
    source.set_tier(
        Actor::Server,
        Tier::Registered,
        WorldScopes::GUEST.union(WorldScopes::CHAT),
    )?;

    // Group 1 (inner) nested inside Group 2 (outer); member joins inner only.
    let (inner_gid, _) = source.create_group(&founder, "Inner", "Inner team", WorldScopes::CHAT)?;
    let (outer_gid, _) =
        source.create_group(&founder, "Outer", "Outer team", WorldScopes::DELEGATE)?;
    source.set_member(
        Actor::Account(&founder),
        inner_gid,
        Member::Account { id: member.clone() },
        Some(Level::Read),
    )?;
    source.set_member(
        Actor::Account(&founder),
        outer_gid,
        Member::Group { id: inner_gid },
        Some(Level::Read),
    )?;

    // Establish mutual friendship between member and friend.
    source.request_friend_as(&member, &friend)?;
    source.accept_friend_as(&friend, &member)?;
    assert!(source.are_friends(&member, &friend));

    let subjects = BTreeSet::from([member.clone(), friend.clone()]);
    let facts = source.replica_facts_for(&subjects)?;

    let mut replica = Directory::new();
    for fact in &facts {
        replica.apply_replica_fact(fact)?;
    }

    assert!(replica.account(&member).is_some());
    assert!(replica.account(&friend).is_some());
    assert!(replica.account(&founder).is_some());
    assert!(replica.account(&unrelated).is_none());
    assert!(replica.is_verified(&member));
    assert!(replica.are_friends(&member, &friend));
    assert_eq!(replica.level_in(&member, outer_gid), Some(Level::Read));
    assert_eq!(replica.ceiling(&member), source.ceiling(&member));
    assert_eq!(replica.ceiling(&friend), source.ceiling(&friend));
    Ok(())
}

#[test]
fn replica_facts_refuse_non_contiguous_group_prefix_fail_closed() -> Result<(), Box<dyn Error>> {
    let mut source = Directory::new();
    let founder = account_key_hex(20);
    let subject = account_key_hex(21);
    source.sign_up_keyed(&founder, "Founder")?;
    source.sign_up_keyed(&subject, "Subject")?;

    // Group 1 is not granted to subject; Group 2 is granted to subject.
    let (_g1, _) = source.create_group(&founder, "G1", "First", WorldScopes::CHAT)?;
    let (g2, _) = source.create_group(&founder, "G2", "Second", WorldScopes::CHAT)?;
    source.set_member(
        Actor::Account(&founder),
        g2,
        Member::Account {
            id: subject.clone(),
        },
        Some(Level::Access),
    )?;

    // Exporting only `subject` would require group 2 without group 1 -> must fail closed.
    let subjects = BTreeSet::from([subject]);
    let export = source.replica_facts_for(&subjects);
    assert!(export.is_err());
    Ok(())
}
