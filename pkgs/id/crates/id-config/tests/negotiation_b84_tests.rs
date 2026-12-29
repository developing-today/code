#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::negotiation` (Refs #10192).

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

fn build_policy() -> NegotiationPolicy {
    let allowlist = BTreeSet::from([
        ProtocolVersion::parse("id/1.0").expect("v1.0"),
        ProtocolVersion::parse("id/2.1").expect("v2.1"),
    ]);
    let floor = ProtocolVersion::parse("id/1.0").expect("floor");
    let capabilities = BTreeMap::from([
        ("sig-verify".to_owned(), CapabilityClass::Required),
        ("compression".to_owned(), CapabilityClass::Optional),
    ]);
    NegotiationPolicy::new("local-node", allowlist, floor, capabilities).expect("valid policy")
}

#[test]
fn protocol_version_parses_canonicalizes_and_rejects_malformed() {
    let v = ProtocolVersion::parse("id/2").expect("major-only parses");
    assert_eq!(v.family(), "id");
    assert_eq!(v.major(), 2);
    assert_eq!(v.minor(), 0);
    assert_eq!(v.canonical(), "id/2.0");

    assert!(matches!(
        ProtocolVersion::parse("invalid"),
        Err(NegotiationError::MalformedVersion(_))
    ));
}

#[test]
fn negotiation_establishes_highest_version_and_binds_transcript() {
    let policy = build_policy();
    let mut neg = Negotiation::new(policy, "peer-alpha").expect("session created");
    assert_eq!(neg.next_round(), 0);
    assert!(!neg.is_closed());

    let offer = PeerOffer {
        peer_identity: "peer-alpha".to_owned(),
        versions: vec!["id/1.0".to_owned(), "id/2.1".to_owned()],
        capabilities: BTreeSet::from(["sig-verify".to_owned(), "compression".to_owned()]),
        round: 0,
    };
    let est = neg.offer(offer.clone()).expect("negotiation succeeds");
    assert_eq!(est.version.canonical(), "id/2.1");
    assert!(est.capabilities.contains("sig-verify"));
    assert!(est.capabilities.contains("compression"));
    assert!(est.transcript.binds("local-node", &offer));
    assert!(
        est.transcript
            .canonical_bytes()
            .starts_with(TRANSCRIPT_DOMAIN.as_bytes())
    );
    assert_eq!(neg.next_round(), 1);
    assert!(neg.established().is_some());
}

#[test]
fn negotiation_rejects_missing_required_capability_and_closes_session() {
    let policy = build_policy();
    let mut neg = Negotiation::new(policy, "peer-beta").expect("session created");
    let bad_offer = PeerOffer {
        peer_identity: "peer-beta".to_owned(),
        versions: vec!["id/2.1".to_owned()],
        capabilities: BTreeSet::from(["compression".to_owned()]),
        round: 0,
    };
    assert!(neg.offer(bad_offer).is_err());
    assert!(neg.is_closed());
}
