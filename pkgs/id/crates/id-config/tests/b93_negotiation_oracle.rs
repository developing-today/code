#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
};

fn base_policy() -> NegotiationPolicy {
    let allowlist = BTreeSet::from([
        ProtocolVersion::parse("id/1.0").unwrap(),
        ProtocolVersion::parse("id/1.2").unwrap(),
    ]);
    let floor = ProtocolVersion::parse("id/1.2").unwrap();
    let capabilities = BTreeMap::from([
        (
            "signature-verification".to_owned(),
            CapabilityClass::Required,
        ),
        ("compression".to_owned(), CapabilityClass::Optional),
    ]);
    NegotiationPolicy::new("local-node", allowlist, floor, capabilities).unwrap()
}

#[test]
fn protocol_version_parse_and_policy_validation() {
    let v = ProtocolVersion::parse("id/2.3").unwrap();
    assert_eq!(v.family(), "id");
    assert_eq!(v.major(), 2);
    assert_eq!(v.minor(), 3);
    assert_eq!(v.canonical(), "id/2.3");
    assert!(ProtocolVersion::parse("malformed").is_err());

    let err = NegotiationPolicy::new(
        "local",
        BTreeSet::from([ProtocolVersion::parse("id/1.0").unwrap()]),
        ProtocolVersion::parse("id/2.0").unwrap(),
        BTreeMap::new(),
    )
    .unwrap_err();
    assert!(matches!(err, NegotiationError::FloorNotAllowlisted { .. }));
}

#[test]
fn negotiation_establishes_highest_common_and_binds_transcript() {
    let mut neg = Negotiation::new(base_policy(), "peer-a").unwrap();
    let offer = PeerOffer {
        peer_identity: "peer-a".to_owned(),
        versions: vec!["id/1.0".to_owned(), "id/1.2".to_owned()],
        capabilities: BTreeSet::from([
            "signature-verification".to_owned(),
            "compression".to_owned(),
        ]),
        round: 0,
    };
    let est = neg.offer(offer.clone()).unwrap();
    assert_eq!(est.version.canonical(), "id/1.2");
    assert!(est.transcript.binds("local-node", &offer));
    assert!(!est.transcript.canonical_bytes().is_empty());
    assert_eq!(neg.next_round(), 1);
    assert!(!neg.is_closed());
}

#[test]
fn negotiation_rejects_floor_downgrade_missing_required_and_stale_round() {
    let mut neg = Negotiation::new(base_policy(), "peer-a").unwrap();
    assert!(matches!(
        neg.offer(PeerOffer {
            peer_identity: "wrong-peer".to_owned(),
            versions: vec!["id/1.2".to_owned()],
            capabilities: BTreeSet::from(["signature-verification".to_owned()]),
            round: 0,
        }),
        Err(NegotiationError::IdentityMismatch { .. })
    ));
    // Wrong-peer offer does not consume round 0.
    assert_eq!(neg.next_round(), 0);

    assert!(matches!(
        neg.offer(PeerOffer {
            peer_identity: "peer-a".to_owned(),
            versions: vec!["id/1.2".to_owned()],
            capabilities: BTreeSet::from(["signature-verification".to_owned()]),
            round: 9,
        }),
        Err(NegotiationError::StaleRound { .. })
    ));

    // Below floor closes initial negotiation permanently.
    assert!(matches!(
        neg.offer(PeerOffer {
            peer_identity: "peer-a".to_owned(),
            versions: vec!["id/1.0".to_owned()],
            capabilities: BTreeSet::from(["signature-verification".to_owned()]),
            round: 0,
        }),
        Err(NegotiationError::VersionBelowFloor { .. })
    ));
    assert!(neg.is_closed());
    assert!(matches!(
        neg.offer(PeerOffer {
            peer_identity: "peer-a".to_owned(),
            versions: vec!["id/1.2".to_owned()],
            capabilities: BTreeSet::from(["signature-verification".to_owned()]),
            round: 1,
        }),
        Err(NegotiationError::SessionClosed)
    ));
}
