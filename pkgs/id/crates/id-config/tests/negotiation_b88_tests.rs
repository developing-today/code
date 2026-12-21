#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

#[test]
fn protocol_version_parse_canonical_and_ordering() {
    let v1 = ProtocolVersion::parse("id/1").unwrap();
    let v1_2 = ProtocolVersion::parse("id/1.2").unwrap();
    let v2 = ProtocolVersion::parse("id/2.0").unwrap();

    assert_eq!(v1.family(), "id");
    assert_eq!(v1.major(), 1);
    assert_eq!(v1.minor(), 0);
    assert_eq!(v1_2.minor(), 2);
    assert!(v1 < v1_2);
    assert!(v1_2 < v2);
    assert!(!v1.canonical().is_empty());
    assert!(ProtocolVersion::parse("invalid-version").is_err());
}

#[test]
fn negotiation_policy_rejects_empty_allowlist_and_unlisted_floor() {
    let empty = NegotiationPolicy::new(
        "node-a",
        BTreeSet::new(),
        ProtocolVersion::parse("id/1").unwrap(),
        BTreeMap::new(),
    );
    assert!(matches!(empty, Err(NegotiationError::EmptyAllowlist)));

    let allowlist = BTreeSet::from([ProtocolVersion::parse("id/2").unwrap()]);
    let unlisted_floor = NegotiationPolicy::new(
        "node-a",
        allowlist,
        ProtocolVersion::parse("id/1").unwrap(),
        BTreeMap::new(),
    );
    assert!(matches!(
        unlisted_floor,
        Err(NegotiationError::FloorNotAllowlisted { .. })
    ));
}

#[test]
fn negotiation_establishes_highest_common_version_and_binds_transcript() {
    let v1 = ProtocolVersion::parse("id/1").unwrap();
    let v2 = ProtocolVersion::parse("id/2").unwrap();
    let mut caps = BTreeMap::new();
    caps.insert("sig-verify".to_owned(), CapabilityClass::Required);
    caps.insert("zstd".to_owned(), CapabilityClass::Optional);

    let policy = NegotiationPolicy::new(
        "node-local",
        BTreeSet::from([v1.clone(), v2.clone()]),
        v1,
        caps,
    )
    .unwrap();
    assert_eq!(
        policy.required_capabilities(),
        BTreeSet::from(["sig-verify".to_owned()])
    );

    let mut session = Negotiation::new(policy, "node-peer").unwrap();
    assert_eq!(session.next_round(), 0);
    assert!(session.established().is_none());
    assert!(!session.is_closed());

    let offer = PeerOffer {
        peer_identity: "node-peer".to_owned(),
        versions: vec!["id/1".to_owned(), "id/2".to_owned()],
        capabilities: BTreeSet::from(["sig-verify".to_owned(), "zstd".to_owned()]),
        round: 0,
    };
    let established = session.offer(offer.clone()).unwrap();
    assert_eq!(established.version, v2);
    assert!(established.capabilities.contains("sig-verify"));
    assert!(established.capabilities.contains("zstd"));
    assert!(established.transcript.binds("node-local", &offer));
    assert!(!established.transcript.canonical_bytes().is_empty());
    assert_eq!(TRANSCRIPT_DOMAIN, "id-config/negotiation-transcript/v1");
}

#[test]
fn negotiation_rejects_wrong_peer_identity_and_missing_required_cap() {
    let v1 = ProtocolVersion::parse("id/1").unwrap();
    let mut caps = BTreeMap::new();
    caps.insert("sig-verify".to_owned(), CapabilityClass::Required);
    let policy =
        NegotiationPolicy::new("node-local", BTreeSet::from([v1.clone()]), v1, caps).unwrap();

    let mut session = Negotiation::new(policy.clone(), "expected-peer").unwrap();
    let wrong_peer = PeerOffer {
        peer_identity: "impostor".to_owned(),
        versions: vec!["id/1".to_owned()],
        capabilities: BTreeSet::from(["sig-verify".to_owned()]),
        round: 0,
    };
    assert!(session.offer(wrong_peer).is_err());

    let mut session2 = Negotiation::new(policy, "expected-peer").unwrap();
    let missing_cap = PeerOffer {
        peer_identity: "expected-peer".to_owned(),
        versions: vec!["id/1".to_owned()],
        capabilities: BTreeSet::new(),
        round: 0,
    };
    assert!(session2.offer(missing_cap).is_err());
}
