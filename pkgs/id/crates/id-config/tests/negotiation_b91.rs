#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

fn sample_policy() -> NegotiationPolicy {
    let mut allowlist = BTreeSet::new();
    allowlist.insert(ProtocolVersion::parse("id/2.0").expect("v2.0"));
    allowlist.insert(ProtocolVersion::parse("id/2.1").expect("v2.1"));
    let floor = ProtocolVersion::parse("id/2.0").expect("floor");
    let mut caps = BTreeMap::new();
    caps.insert("signature-verification".to_owned(), CapabilityClass::Required);
    caps.insert("compression".to_owned(), CapabilityClass::Optional);
    NegotiationPolicy::new("local-node", allowlist, floor, caps).expect("valid policy")
}

#[test]
fn protocol_version_parses_canonical_and_rejects_malformed() {
    let v = ProtocolVersion::parse("id/2.1").expect("valid version");
    assert_eq!(v.family(), "id");
    assert_eq!(v.major(), 2);
    assert_eq!(v.minor(), 1);
    assert_eq!(v.canonical(), "id/2.1");

    for bad in ["", "id", "id/", "/2.0", "id/two", "id/2.1.3"] {
        assert!(ProtocolVersion::parse(bad).is_err(), "expected err for {bad:?}");
    }
}

#[test]
fn negotiation_establishes_highest_common_version_and_binds_transcript() {
    let policy = sample_policy();
    let mut neg = Negotiation::new(policy, "peer-a").expect("new negotiation");
    assert_eq!(neg.next_round(), 1);
    assert!(!neg.is_closed());

    let offer = PeerOffer {
        peer_identity: "peer-a".to_owned(),
        versions: vec!["id/2.0".to_owned(), "id/2.1".to_owned()],
        capabilities: BTreeSet::from([
            "signature-verification".to_owned(),
            "compression".to_owned(),
        ]),
        round: 1,
    };
    let est = neg.offer(offer.clone()).expect("negotiation succeeds");
    assert_eq!(est.version.canonical(), "id/2.1");
    assert!(est.capabilities.contains("signature-verification"));
    assert!(est.transcript.binds("local-node", &offer));
    let bytes = est.transcript.canonical_bytes();
    assert!(bytes.starts_with(TRANSCRIPT_DOMAIN.as_bytes()));
    assert!(neg.established().is_some());
}

#[test]
fn negotiation_rejects_missing_required_cap_and_closes_session() {
    let policy = sample_policy();
    let mut neg = Negotiation::new(policy, "peer-b").expect("new negotiation");
    let bad_offer = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.1".to_owned()],
        capabilities: BTreeSet::from(["compression".to_owned()]),
        round: 1,
    };
    let err = neg.offer(bad_offer).expect_err("missing required cap must fail");
    assert_eq!(
        err,
        NegotiationError::RequiredCapabilityMissing("signature-verification".to_owned())
    );
    assert!(neg.is_closed());

    let retry = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.1".to_owned()],
        capabilities: BTreeSet::from(["signature-verification".to_owned()]),
        round: 1,
    };
    assert_eq!(neg.offer(retry), Err(NegotiationError::SessionClosed));
}
