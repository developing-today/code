#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_directory::directory` (Refs #10192).

use id_caps::world_scopes::WorldScopes;
use id_directory::directory::{Actor, Directory, Level, Member, Tier, normalize_email};

#[test]
fn directory_sign_up_verify_and_email_confirmation_update_ceiling() {
    let mut dir = Directory::new();
    let (cred, _) = dir.sign_up("Alice").expect("sign_up succeeds");
    let account_id = dir.account_for(&cred).expect("credential authenticates");
    assert!(!dir.is_verified(&account_id));
    assert_eq!(dir.anonymous_ceiling(), WorldScopes::GUEST);

    // Non-server actor cannot verify accounts.
    assert!(
        dir.verify_account(Actor::Account(&account_id), &account_id)
            .is_err()
    );

    dir.verify_account(Actor::Server, &account_id)
        .expect("server verifies account");
    assert!(dir.is_verified(&account_id));
    assert!(dir.ceiling(&account_id).contains(WorldScopes::DELEGATE));

    let norm = normalize_email("  Alice@Example.COM ").expect("email normalizes");
    assert_eq!(norm, "alice@example.com");
    dir.confirm_email(Actor::Server, &account_id, "Alice@Example.COM")
        .expect("email confirmed");
    assert_eq!(
        dir.account_for_email("alice@example.com").as_deref(),
        Some(account_id.as_str())
    );
}

#[test]
fn directory_group_creation_membership_and_tier_updates() {
    let mut dir = Directory::new();
    let (cred_a, _) = dir.sign_up("Founder").expect("sign_up founder");
    let (cred_b, _) = dir.sign_up("Member").expect("sign_up member");
    let founder = dir.account_for(&cred_a).expect("founder id");
    let member = dir.account_for(&cred_b).expect("member id");

    let (gid, _) = dir
        .create_group(&founder, "Core", "Core team", WorldScopes::GUEST)
        .expect("group created");
    assert_eq!(dir.level_in(&founder, gid), Some(Level::Admin));
    assert_eq!(dir.group(gid).map(|g| g.name.as_str()), Some("Core"));

    dir.set_member(
        Actor::Account(&founder),
        gid,
        Member::Account { id: member.clone() },
        Some(Level::Moderator),
    )
    .expect("member promoted");
    assert_eq!(dir.level_in(&member, gid), Some(Level::Moderator));
    assert!(dir.is_moderator(&member));

    dir.set_tier(Actor::Server, Tier::Registered, WorldScopes::GUEST)
        .expect("server sets tier");
}

#[test]
fn directory_friend_request_accept_and_remove_lifecycle() {
    let mut dir = Directory::new();
    let (cred_a, _) = dir.sign_up("A").expect("sign_up A");
    let (cred_b, _) = dir.sign_up("B").expect("sign_up B");
    let a = dir.account_for(&cred_a).expect("id A");
    let b = dir.account_for(&cred_b).expect("id B");

    dir.request_friend_as(&a, &b).expect("friend requested");
    let (incoming, outgoing) = dir.pending_for(&b);
    assert_eq!(incoming, vec![a.clone()]);
    assert!(outgoing.is_empty());

    dir.accept_friend_as(&b, &a).expect("friend accepted");
    assert!(dir.are_friends(&a, &b));
    assert_eq!(dir.friends_of(&a), vec![b.clone()]);

    dir.remove_friend_as(&a, &b).expect("friend removed");
    assert!(!dir.are_friends(&a, &b));
}
