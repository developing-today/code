#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

#[test]
fn protocol_version_parse_and_canonical_format() {
    assert_eq!(TRANSCRIPT_DOMAIN, "id-config/negotiation-transcript/v1");
    let v = ProtocolVersion::parse("id/2.3").unwrap();
    assert_eq!(v.family(), "id");
    assert_eq!(v.major(), 2);
    assert_eq!(v.minor(), 3);
    assert_eq!(v.canonical(), "id/2.3");
    assert!(ProtocolVersion::parse("invalid").is_err());
}

#[test]
fn policy_validates_identity_allowlist_and_floor() {
    let v1 = ProtocolVersion::parse("id/1.0").unwrap();
    let v2 = ProtocolVersion::parse("id/2.0").unwrap();
    let empty_caps = BTreeMap::new();

    assert_eq!(
        NegotiationPolicy::new(
            "",
            BTreeSet::from([v1.clone()]),
            v1.clone(),
            empty_caps.clone()
        ),
        Err(NegotiationError::EmptyLocalIdentity)
    );
    assert_eq!(
        NegotiationPolicy::new("local", BTreeSet::new(), v1.clone(), empty_caps.clone()),
        Err(NegotiationError::EmptyAllowlist)
    );
    assert!(matches!(
        NegotiationPolicy::new("local", BTreeSet::from([v1]), v2, empty_caps),
        Err(NegotiationError::FloorNotAllowlisted { .. })
    ));
}

#[test]
fn negotiation_establishes_matching_offer_and_binds_transcript() {
    let v1 = ProtocolVersion::parse("id/1.0").unwrap();
    let v2 = ProtocolVersion::parse("id/2.0").unwrap();
    let mut caps = BTreeMap::new();
    caps.insert("auth".to_owned(), CapabilityClass::Required);
    caps.insert("compress".to_owned(), CapabilityClass::Optional);

    let policy =
        NegotiationPolicy::new("node-a", BTreeSet::from([v1.clone(), v2]), v1, caps).unwrap();
    assert_eq!(
        policy.required_capabilities(),
        BTreeSet::from(["auth".to_owned()])
    );

    let mut neg = Negotiation::new(policy, "node-b").unwrap();
    assert_eq!(neg.next_round(), 0);
    assert!(!neg.is_closed());

    let offer = PeerOffer {
        peer_identity: "node-b".to_owned(),
        versions: vec!["id/2.0".to_owned()],
        capabilities: BTreeSet::from(["auth".to_owned(), "compress".to_owned()]),
        round: 0,
    };
    let est = neg.offer(offer.clone()).unwrap();
    assert!(est.transcript.binds("node-a", &offer));
    assert!(!est.transcript.canonical_bytes().is_empty());
    assert!(neg.established().is_some());
    assert_eq!(neg.next_round(), 1);
}
