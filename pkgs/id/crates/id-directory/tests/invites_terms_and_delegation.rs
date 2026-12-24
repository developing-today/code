#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_directory::invites::{
    InviteEvent, InviteSource, InviteTarget, InviteTerms, LINK_DEFAULT_LIFETIME_MS,
    LINK_DEFAULT_USES_CAP, MAX_SOURCE_DEPTH,
};
use id_events::groups::Role;
use iroh_base::{EndpointAddr, SecretKey, TransportAddr};
use iroh_tickets::endpoint::EndpointTicket;

fn make_ticket(seed: u8) -> EndpointTicket {
    let id = SecretKey::from_bytes(&[seed; 32]).public();
    let ip = format!("203.0.113.{seed}:4433").parse().unwrap();
    EndpointTicket::new(EndpointAddr::from_parts(id, [TransportAddr::Ip(ip)]))
}

#[test]
fn source_link_defaults_and_depth_bounds() {
    assert_eq!(InviteSource::OpenDelegation.default_depth(), 1);
    assert_eq!(InviteSource::ModeratorGrant.default_depth(), 0);

    let target = InviteTarget::World {
        world: [1u8; 32],
        fronting_group: [2u8; 32],
    };
    assert_eq!(target.group(), [2u8; 32]);

    let terms = InviteTerms::link(InviteSource::OpenDelegation, target, Role::Read, 1_000);
    assert_eq!(terms.expires_ms, 1_000 + LINK_DEFAULT_LIFETIME_MS);
    assert_eq!(terms.uses_cap, Some(LINK_DEFAULT_USES_CAP));
    assert_eq!(terms.depth_remaining, 1);

    assert!(terms.clone().with_depth(MAX_SOURCE_DEPTH).is_ok());
    assert!(terms.with_depth(MAX_SOURCE_DEPTH + 1).is_err());
}

#[test]
fn child_terms_decrement_depth_and_enforce_redeemer_and_uses_cap() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let ticket = make_ticket(31);
    let target = InviteTarget::Group([3u8; 32]);
    let root_terms =
        InviteTerms::source(InviteSource::OpenDelegation, target, Role::Manage, 50_000)
            .with_depth(2)
            .unwrap();
    let root = InviteEvent::sign_terms(&key, &ticket, root_terms).unwrap();

    // Child depth must be strictly less than parent depth.
    assert!(
        root.body
            .child_terms(target, Role::Write, 40_000, 2, Some(3), None, None)
            .is_err()
    );

    let alice = [0xAAu8; 32];
    let bob = [0xBBu8; 32];
    let child_terms = root
        .body
        .child_terms(target, Role::Write, 40_000, 1, Some(2), Some(alice), None)
        .unwrap();
    let child = InviteEvent::sign_terms(&key, &ticket, child_terms).unwrap();
    assert_eq!(child.body.parent_digest, Some(root.body.digest()));
    assert!(child.body.check_redeemer(&alice).is_ok());
    assert!(child.body.check_redeemer(&bob).is_err());
    assert!(child.body.admits_redemption(0));
    assert!(child.body.admits_redemption(1));
    assert!(!child.body.admits_redemption(2));
}
