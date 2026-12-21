#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_directory::invites::{
    CapabilityPin, InviteEvent, InviteSource, InviteTarget, InviteTerms, PinRedemption,
    ReleaseMessageSetLookup,
};
use id_events::groups::Role;
use iroh_base::{EndpointAddr, SecretKey, TransportAddr};
use iroh_tickets::endpoint::EndpointTicket;

struct StaticLookup(Option<BTreeSet<String>>);

impl ReleaseMessageSetLookup for StaticLookup {
    fn message_set(&self, _pin: &CapabilityPin) -> Option<BTreeSet<String>> {
        self.0.clone()
    }
}

fn make_ticket(seed: u8) -> EndpointTicket {
    let id = SecretKey::from_bytes(&[seed; 32]).public();
    let ip = format!("203.0.113.{seed}:4433").parse().unwrap();
    EndpointTicket::new(EndpointAddr::from_parts(id, [TransportAddr::Ip(ip)]))
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn pin_redemption_covers_all_four_outcomes() {
    let key = SigningKey::from_bytes(&[12u8; 32]);
    let ticket = make_ticket(41);
    let target = InviteTarget::Group([4u8; 32]);

    let no_pin_ev = InviteEvent::sign(&key, &[4u8; 32], Role::Read, 10_000, &ticket);
    assert_eq!(
        no_pin_ev
            .body
            .pin_redemption(&StaticLookup(None), &set(&["chat"])),
        PinRedemption::NoPin
    );

    let pin = CapabilityPin {
        release_identity: [5u8; 32],
        table_version: 2,
    };
    let terms = InviteTerms::source(InviteSource::ModeratorGrant, target, Role::Read, 10_000)
        .with_capability_pin(pin);
    let pinned_ev = InviteEvent::sign_terms(&key, &ticket, terms).unwrap();

    assert_eq!(
        pinned_ev
            .body
            .pin_redemption(&StaticLookup(None), &set(&["chat"])),
        PinRedemption::PinUnusable
    );

    let pinned_set = StaticLookup(Some(set(&["chat", "voice"])));
    assert_eq!(
        pinned_ev.body.pin_redemption(&pinned_set, &set(&["chat"])),
        PinRedemption::SeedBaseline(set(&["chat"]))
    );
    assert_eq!(
        pinned_ev
            .body
            .pin_redemption(&pinned_set, &set(&["chat", "camera"])),
        PinRedemption::NoticeBeforeConnect(set(&["camera"]))
    );
}
