//! Integration contract tests for `id_config::negotiation` (Refs #10195).
//!
//! Covers `ProtocolVersion` parsing and canonical ordering, `CapabilityClass`
//! helpers, `NegotiationPolicy` queries, session state transitions, downgrade
//! rejection, and transcript binding.

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

fn v(raw: &str) -> Result<ProtocolVersion, NegotiationError> {
    ProtocolVersion::parse(raw)
}

fn make_policy() -> Result<NegotiationPolicy, NegotiationError> {
    let allowlist = BTreeSet::from([v("id/1.0")?, v("id/2.0")?, v("id/2.10")?]);
    let floor = v("id/2.0")?;
    let capabilities = BTreeMap::from([
        ("sig".to_owned(), CapabilityClass::Required),
        ("replay".to_owned(), CapabilityClass::Required),
        ("compress".to_owned(), CapabilityClass::Optional),
    ]);
    NegotiationPolicy::new("node-local", allowlist, floor, capabilities)
}

#[test]
fn protocol_version_parses_canonically_and_orders_numerically() {
    assert_eq!(TRANSCRIPT_DOMAIN, "id-config/negotiation-transcript/v1");
    let v2 = v("id/2");
    let v2_0 = v("id/2.0");
    let v2_9 = v("id/2.9");
    let v2_10 = v("id/2.10");
    assert_eq!(v2, v2_0);
    if let (Ok(a), Ok(b), Ok(c)) = (v2_0, v2_9, v2_10) {
        assert_eq!(a.family(), "id");
        assert_eq!(a.major(), 2);
        assert_eq!(a.minor(), 0);
        assert_eq!(a.canonical(), "id/2.0");
        assert!(a < b);
        assert!(b < c);
    } else {
        assert!(false);
    }
    for bad in ["", "id", "/2", "id/", "id/2.1.0", "id/a", "id /2"] {
        assert!(v(bad).is_err());
    }
}

#[test]
fn capability_class_and_policy_helpers_agree() {
    assert_eq!(CapabilityClass::Required.as_str(), "required");
    assert!(CapabilityClass::Required.is_required());
    assert!(!CapabilityClass::Required.is_optional());
    assert_eq!(CapabilityClass::Optional.as_str(), "optional");
    assert!(CapabilityClass::Optional.is_optional());
    assert!(!CapabilityClass::Optional.is_required());

    if let Ok(policy) = make_policy() {
        assert_eq!(
            policy.required_capabilities(),
            BTreeSet::from(["replay".to_owned(), "sig".to_owned()])
        );
        assert_eq!(
            policy.optional_capabilities(),
            BTreeSet::from(["compress".to_owned()])
        );
        assert_eq!(
            policy.highest_allowlisted().map(ProtocolVersion::canonical).as_deref(),
            Some("id/2.10")
        );
        assert_eq!(policy.capability_class("sig"), Some(CapabilityClass::Required));
        assert_eq!(policy.capability_class("missing"), None);
    } else {
        assert!(false);
    }
}

#[test]
fn negotiation_establishes_upgrades_and_binds_transcript() {
    let policy = make_policy();
    assert!(policy.is_ok());
    if let Ok(pol) = policy {
        let neg = Negotiation::new(pol.clone(), "peer-a");
        assert!(neg.is_ok());
        if let Ok(mut session) = neg {
            assert!(session.is_awaiting());
            assert!(!session.is_established());
            assert!(!session.is_closed());
            assert_eq!(session.expected_peer(), "peer-a");
            assert_eq!(session.next_round(), 1);

            let offer1 = PeerOffer {
                peer_identity: "peer-a".to_owned(),
                versions: vec!["id/2.0".to_owned()],
                capabilities: BTreeSet::from(["sig".to_owned(), "replay".to_owned()]),
                round: 1,
            };
            let est1 = session.offer(offer1.clone());
            assert!(est1.is_ok());
            assert!(session.is_established());
            assert_eq!(session.next_round(), 2);
            if let Ok(established) = est1 {
                assert!(established.has_capability("sig"));
                assert_eq!(established.capability_count(), 2);
                assert!(established.transcript.binds("node-local", &offer1));
                assert!(!established.transcript.canonical_bytes().is_empty());
            }

            let downgrade_offer = PeerOffer {
                peer_identity: "peer-a".to_owned(),
                versions: vec!["id/2.0".to_owned()],
                capabilities: BTreeSet::from(["sig".to_owned()]),
                round: 2,
            };
            let rejected = session.offer(downgrade_offer);
            assert!(rejected.is_err());
            if let Err(err) = rejected {
                assert!(err.is_downgrade());
                assert!(!err.code().is_empty());
            }
            assert!(session.is_established());
            assert!(!session.is_closed());
        }
    }
}
