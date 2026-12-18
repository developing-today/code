#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
fn group_lifecycle_member_permissions_and_ceilings() {
    let mut dir = Directory::new();
    let alice = key_hex(110);
    let bob = key_hex(111);
    dir.sign_up_keyed(&alice, "Alice").unwrap();
    dir.sign_up_keyed(&bob, "Bob").unwrap();

    dir.set_tier(Actor::Server, Tier::Anonymous, WorldScopes::JOIN)
        .unwrap();
    assert_eq!(dir.anonymous_ceiling(), WorldScopes::JOIN);

    let (gid, _) = dir
        .create_group(&alice, "Builders", "Build things", WorldScopes::BUILDER)
        .unwrap();
    assert_eq!(dir.level_in(&alice, gid), Some(Level::Admin));
    assert!(dir.group(gid).is_some());

    // Founder grants Bob Manage; Bob can grant up to Write, not Admin.
    dir.set_member(
        Actor::Account(&alice),
        gid,
        Member::Account { id: bob.clone() },
        Some(Level::Manage),
    )
    .unwrap();
    assert_eq!(dir.level_in(&bob, gid), Some(Level::Manage));
    assert!(dir.ceiling(&bob).contains(WorldScopes::BUILDER));
    assert_eq!(dir.members_of(gid).len(), 2);

    // Non-admin cannot toggle public visibility or delete group.
    assert!(dir.set_public(Actor::Account(&bob), gid, true).is_err());
    dir.set_public(Actor::Account(&alice), gid, true).unwrap();
    assert!(dir.group(gid).unwrap().public);

    dir.update_group(
        Actor::Account(&alice),
        gid,
        "Core Builders",
        "Updated desc",
        WorldScopes::BUILDER,
    )
    .unwrap();
    assert_eq!(dir.group(gid).unwrap().name, "Core Builders");

    assert!(dir.delete_group(Actor::Account(&bob), gid).is_err());
    dir.delete_group(Actor::Account(&alice), gid).unwrap();
    assert!(dir.group(gid).is_none());
}
