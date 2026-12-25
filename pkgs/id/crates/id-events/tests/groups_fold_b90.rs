#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::fold::fold;
use id_events::groups::{Body, Create, Event, Outcome, Policy, Role, Template};
use p2panda_core::Hash;

#[test]
fn fold_empty_event_slice_produces_empty_projection() {
    let proj = fold(&[]).unwrap();
    assert_eq!(proj.groups().count(), 0);
    let unknown = Hash::digest(b"missing");
    assert!(proj.group(&unknown).is_none());
    assert!(!proj.takes_effect(&unknown));
}

#[test]
fn fold_create_event_initializes_active_group_and_members() {
    let admin = [0x01u8; 32];
    let writer = [0x02u8; 32];
    let group_id = Hash::digest(b"team-group-1");

    let create = Event {
        id: group_id,
        author: admin,
        after: Vec::new(),
        group: None,
        at: Some(100),
        body: Body::Create(Create {
            // Template::Custom is what production's own normal-group
            // create uses (id_groups::groups::actions::create) for a
            // hand-built member list with the default policy.
            template: Template::Custom,
            policy: Policy::default(),
            // Current new_group rules (fold.rs): the author is added as
            // manager automatically and must not be listed in members,
            // and admins_on_create is friendship-only.
            members: vec![(writer, Role::Write)],
            admins_on_create: false,
        }),
    };

    let proj = fold(&[create]).unwrap();
    // Current API: takes_effect covers only candidate operations (grants,
    // vetoes, membership and device ops — fold::is_candidate); a create's
    // effect is read from its outcome.
    assert_eq!(proj.outcome(&group_id), Some(&Outcome::Applied));
    let view = proj.group(&group_id).unwrap();
    assert!(view.is_active());
    assert_eq!(view.members.get(&admin), Some(&Role::Admin));
    assert_eq!(view.members.get(&writer), Some(&Role::Write));
}

#[test]
fn projection_friends_is_false_for_unrelated_keys() {
    let proj = fold(&[]).unwrap();
    assert!(!proj.friends(&[0x01u8; 32], &[0x02u8; 32]));
    assert_eq!(proj.account_device_count(&[0x01u8; 32]), 0);
}
