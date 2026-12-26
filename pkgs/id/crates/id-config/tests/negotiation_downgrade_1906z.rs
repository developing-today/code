#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

fn versions(items: &[&str]) -> BTreeSet<ProtocolVersion> {
    items
        .iter()
        .map(|raw| ProtocolVersion::parse(raw).unwrap())
        .collect()
}

fn caps(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn sample_policy() -> NegotiationPolicy {
    let mut capabilities = BTreeMap::new();
    capabilities.insert("auth".to_owned(), CapabilityClass::Required);
    capabilities.insert("replay".to_owned(), CapabilityClass::Required);
    capabilities.insert("compression".to_owned(), CapabilityClass::Optional);

    NegotiationPolicy::new(
        "node-local",
        versions(&["id/2.0", "id/2.1", "id/2.10"]),
        ProtocolVersion::parse("id/2.0").unwrap(),
        capabilities,
    )
    .unwrap()
}

#[test]
fn protocol_version_parses_canonically_and_orders_numerically() {
    let v2 = ProtocolVersion::parse("id/2").unwrap();
    let v2_9 = ProtocolVersion::parse("id/2.9").unwrap();
    let v2_10 = ProtocolVersion::parse("id/2.10").unwrap();

    assert_eq!(v2.family(), "id");
    assert_eq!(v2.major(), 2);
    assert_eq!(v2.minor(), 0);
    assert_eq!(v2.canonical(), "id/2.0");
    assert!(v2_10 > v2_9);

    assert!(matches!(
        ProtocolVersion::parse("id/2.0.1"),
        Err(NegotiationError::MalformedVersion(_))
    ));
    assert!(matches!(
        ProtocolVersion::parse(" id/2.0"),
        Err(NegotiationError::MalformedVersion(_))
    ));
}

#[test]
fn negotiation_selects_highest_mutual_version_and_rejects_renegotiation_downgrade() {
    let policy = sample_policy();
    assert_eq!(
        policy.highest_allowlisted(),
        Some(&ProtocolVersion::parse("id/2.10").unwrap())
    );
    assert_eq!(
        policy.capability_class("auth"),
        Some(CapabilityClass::Required)
    );
    assert_eq!(
        policy.capability_class("compression"),
        Some(CapabilityClass::Optional)
    );

    let mut session = Negotiation::new(policy, "peer-remote").unwrap();
    assert!(session.is_awaiting());
    assert_eq!(session.next_round(), 0);

    let offer0 = PeerOffer {
        peer_identity: "peer-remote".to_owned(),
        versions: vec!["id/2.0".to_owned(), "id/2.1".to_owned()],
        capabilities: caps(&["auth", "replay", "compression"]),
        round: 0,
    };
    let est = session.offer(offer0.clone()).unwrap();
    assert!(session.is_established());
    assert_eq!(est.version, ProtocolVersion::parse("id/2.1").unwrap());
    assert!(est.has_capability("auth"));
    assert!(est.has_capability("compression"));
    assert_eq!(est.capability_count(), 3);
    assert!(est.transcript.binds("node-local", &offer0));
    assert!(
        est.transcript
            .canonical_bytes()
            .starts_with(TRANSCRIPT_DOMAIN.as_bytes())
    );

    // Renegotiation that drops an established capability or lowers version is rejected as downgrade,
    // leaving the established session intact.
    let downgrade_offer = PeerOffer {
        peer_identity: "peer-remote".to_owned(),
        versions: vec!["id/2.0".to_owned()],
        capabilities: caps(&["auth", "replay", "compression"]),
        round: 1,
    };
    let err = session.offer(downgrade_offer).unwrap_err();
    assert!(err.is_downgrade());
    assert!(session.is_established());
    assert_eq!(
        session.established().unwrap().version,
        ProtocolVersion::parse("id/2.1").unwrap()
    );

    // Upgrade to id/2.10 in round 2 succeeds.
    let upgrade_offer = PeerOffer {
        peer_identity: "peer-remote".to_owned(),
        versions: vec!["id/2.10".to_owned()],
        capabilities: caps(&["auth", "replay", "compression"]),
        round: 2,
    };
    let upgraded = session.offer(upgrade_offer).unwrap();
    assert_eq!(upgraded.version, ProtocolVersion::parse("id/2.10").unwrap());
}

#[test]
fn failed_initial_offer_closes_session_and_prevents_silent_fallback() {
    let mut session = Negotiation::new(sample_policy(), "peer-remote").unwrap();

    // Missing required capability "replay" rejects initial offer and closes session.
    let weak_offer = PeerOffer {
        peer_identity: "peer-remote".to_owned(),
        versions: vec!["id/2.1".to_owned()],
        capabilities: caps(&["auth"]),
        round: 0,
    };
    let err = session.offer(weak_offer).unwrap_err();
    assert!(err.is_downgrade());
    assert!(session.is_closed());

    // Subsequent offer on closed session is rejected with SessionClosed.
    let retry = PeerOffer {
        peer_identity: "peer-remote".to_owned(),
        versions: vec!["id/2.1".to_owned()],
        capabilities: caps(&["auth", "replay"]),
        round: 1,
    };
    assert!(matches!(
        session.offer(retry),
        Err(NegotiationError::SessionClosed)
    ));
}
