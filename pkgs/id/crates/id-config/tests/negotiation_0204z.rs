//! Integration tests for `id_config::negotiation` protocol/capability
//! negotiation, downgrade rejection, round tracking, and transcript binding.
//!
//! Refs #10195.

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

fn ver(raw: &str) -> Result<ProtocolVersion, NegotiationError> {
    ProtocolVersion::parse(raw)
}

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn standard_policy() -> Result<NegotiationPolicy, NegotiationError> {
    let allowlist = [ver("id/1.0")?, ver("id/2.0")?, ver("id/2.1")?]
        .into_iter()
        .collect();
    let mut capabilities = BTreeMap::new();
    capabilities.insert("signature".to_owned(), CapabilityClass::Required);
    capabilities.insert("replay".to_owned(), CapabilityClass::Required);
    capabilities.insert("delta_sync".to_owned(), CapabilityClass::Optional);
    capabilities.insert("compression".to_owned(), CapabilityClass::Optional);
    NegotiationPolicy::new("local-node-a", allowlist, ver("id/2.0")?, capabilities)
}

#[test]
fn protocol_version_parse_ordering_and_serde_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
    let v_short = ProtocolVersion::parse("id/2")?;
    let v_zero = ProtocolVersion::parse("id/2.0")?;
    let v_minor = ProtocolVersion::parse("id/2.5")?;

    assert_eq!(v_short, v_zero);
    assert_eq!(v_short.family(), "id");
    assert_eq!(v_short.major(), 2);
    assert_eq!(v_short.minor(), 0);
    assert_eq!(v_short.canonical(), "id/2.0");
    assert!(v_zero < v_minor);

    let encoded = serde_json::to_string(&v_minor)?;
    let decoded: ProtocolVersion = serde_json::from_str(&encoded)?;
    assert_eq!(decoded, v_minor);

    for bad in ["", "id", "id/", "/2.0", "id/two", "id/2.0.1"] {
        let err = ProtocolVersion::parse(bad);
        assert!(matches!(err, Err(NegotiationError::MalformedVersion(_))));
    }
    Ok(())
}

#[test]
fn policy_validation_and_helpers_enforce_invariants() -> Result<(), Box<dyn std::error::Error>> {
    let v1 = ver("id/1.0")?;
    let v2 = ver("id/2.0")?;
    let allow = [v2.clone()].into_iter().collect::<BTreeSet<_>>();

    assert_eq!(
        NegotiationPolicy::new("   ", allow.clone(), v2.clone(), BTreeMap::new()),
        Err(NegotiationError::EmptyLocalIdentity)
    );
    assert_eq!(
        NegotiationPolicy::new("node-a", BTreeSet::new(), v2.clone(), BTreeMap::new()),
        Err(NegotiationError::EmptyAllowlist)
    );
    assert_eq!(
        NegotiationPolicy::new("node-a", allow.clone(), v1.clone(), BTreeMap::new()),
        Err(NegotiationError::FloorNotAllowlisted {
            floor: "id/1.0".to_owned(),
        })
    );

    let mut bad_caps = BTreeMap::new();
    bad_caps.insert(" ".to_owned(), CapabilityClass::Optional);
    assert_eq!(
        NegotiationPolicy::new("node-a", allow, v2, bad_caps),
        Err(NegotiationError::EmptyCapabilityName)
    );

    let policy = standard_policy()?;
    assert_eq!(
        policy.required_capabilities(),
        cap_set(&["replay", "signature"])
    );
    assert_eq!(
        policy.optional_capabilities(),
        cap_set(&["compression", "delta_sync"])
    );
    assert_eq!(policy.highest_allowlisted(), Some(&ver("id/2.1")?));
    assert!(policy.is_allowlisted(&ver("id/2.0")?));
    assert!(!policy.is_allowlisted(&ver("id/3.0")?));
    assert!(policy.meets_floor(&ver("id/2.0")?));
    assert!(!policy.meets_floor(&ver("id/1.0")?));
    assert_eq!(
        policy.capability_class("signature"),
        Some(CapabilityClass::Required)
    );
    assert_eq!(
        policy.capability_class("delta_sync"),
        Some(CapabilityClass::Optional)
    );
    assert_eq!(policy.capability_class("unknown"), None);

    assert_eq!(CapabilityClass::Required.as_str(), "required");
    assert!(CapabilityClass::Required.is_required());
    assert!(!CapabilityClass::Required.is_optional());
    assert_eq!(CapabilityClass::Optional.as_str(), "optional");
    assert!(CapabilityClass::Optional.is_optional());
    assert!(!CapabilityClass::Optional.is_required());
    Ok(())
}

#[test]
fn initial_offer_downgrade_closes_session_permanently() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Negotiation::new(standard_policy()?, "peer-b")?;
    assert!(session.is_awaiting());
    assert!(!session.is_established());
    assert!(!session.is_closed());
    assert_eq!(session.expected_peer(), "peer-b");
    assert_eq!(session.next_round(), 0);

    let below_floor = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/1.0".to_owned()],
        capabilities: cap_set(&["signature", "replay"]),
        round: 0,
    };
    let err = session.offer(below_floor);
    assert_eq!(
        err,
        Err(NegotiationError::VersionBelowFloor {
            best: "id/1.0".to_owned(),
            floor: "id/2.0".to_owned(),
        })
    );
    if let Err(ref e) = err {
        assert!(e.is_downgrade());
        assert!(!e.is_pre_evaluation_rejection());
        assert_eq!(e.code(), "version_below_floor");
    }
    assert!(session.is_closed());
    assert_eq!(session.next_round(), 1);
    assert!(session.established().is_none());

    // A closed session never resumes even if a valid round-1 offer arrives.
    let valid_retry = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.1".to_owned()],
        capabilities: cap_set(&["signature", "replay", "delta_sync"]),
        round: 1,
    };
    let closed_err = session.offer(valid_retry);
    assert_eq!(closed_err, Err(NegotiationError::SessionClosed));
    if let Err(ref e) = closed_err {
        assert!(e.is_pre_evaluation_rejection());
        assert!(!e.is_downgrade());
    }
    Ok(())
}

#[test]
fn pre_evaluation_rejections_preserve_round_and_session_state()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = Negotiation::new(standard_policy()?, "peer-b")?;

    let wrong_peer = PeerOffer {
        peer_identity: "peer-impostor".to_owned(),
        versions: vec!["id/2.0".to_owned()],
        capabilities: cap_set(&["signature", "replay"]),
        round: 0,
    };
    let e_peer = session.offer(wrong_peer);
    assert!(matches!(
        e_peer,
        Err(NegotiationError::IdentityMismatch { .. })
    ));
    assert_eq!(session.next_round(), 0);
    assert!(session.is_awaiting());

    let wrong_round = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.0".to_owned()],
        capabilities: cap_set(&["signature", "replay"]),
        round: 3,
    };
    let e_round = session.offer(wrong_round);
    assert_eq!(
        e_round,
        Err(NegotiationError::StaleRound {
            expected: 0,
            found: 3,
        })
    );
    assert_eq!(session.next_round(), 0);
    assert!(session.is_awaiting());

    let malformed = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["not-a-version".to_owned()],
        capabilities: cap_set(&["signature", "replay"]),
        round: 0,
    };
    let e_malformed = session.offer(malformed);
    assert!(matches!(
        e_malformed,
        Err(NegotiationError::MalformedVersion(_))
    ));
    assert_eq!(session.next_round(), 0);
    assert!(session.is_awaiting());

    let good_offer = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.0".to_owned()],
        capabilities: cap_set(&["signature", "replay"]),
        round: 0,
    };
    let established = session.offer(good_offer)?;
    assert_eq!(established.version, ver("id/2.0")?);
    assert!(session.is_established());
    assert_eq!(session.next_round(), 1);
    Ok(())
}

#[test]
fn renegotiation_upgrade_succeeds_while_downgrade_keeps_baseline()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = Negotiation::new(standard_policy()?, "peer-b")?;

    let initial = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.0".to_owned(), "id/1.0".to_owned()],
        capabilities: cap_set(&["signature", "replay", "delta_sync"]),
        round: 0,
    };
    let est0 = session.offer(initial.clone())?;
    assert_eq!(est0.version, ver("id/2.0")?);
    assert_eq!(est0.capability_count(), 3);
    assert!(est0.has_capability("delta_sync"));
    assert!(!est0.has_capability("compression"));
    assert!(est0.transcript.binds("local-node-a", &initial));
    assert!(!est0.transcript.binds("other-node", &initial));

    let canonical = est0.transcript.canonical_bytes();
    let expected_prefix = format!("{TRANSCRIPT_DOMAIN}\n");
    assert!(canonical.starts_with(expected_prefix.as_bytes()));

    // Round 1: dropping previously negotiated optional capability is a downgrade.
    let drop_cap = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.0".to_owned()],
        capabilities: cap_set(&["signature", "replay"]),
        round: 1,
    };
    let downgrade_err = session.offer(drop_cap);
    assert!(matches!(
        downgrade_err,
        Err(NegotiationError::SessionDowngrade(_))
    ));
    if let Err(ref e) = downgrade_err {
        assert!(e.is_downgrade());
        assert_eq!(e.code(), "session_downgrade");
    }
    // Session stays established at round-0 baseline and advances round to 2.
    assert!(session.is_established());
    assert_eq!(session.next_round(), 2);
    assert_eq!(session.established(), Some(&est0));

    // Round 2: upgrading version and adding optional capability succeeds.
    let upgrade = PeerOffer {
        peer_identity: "peer-b".to_owned(),
        versions: vec!["id/2.0".to_owned(), "id/2.1".to_owned()],
        capabilities: cap_set(&["signature", "replay", "delta_sync", "compression"]),
        round: 2,
    };
    let est2 = session.offer(upgrade.clone())?;
    assert_eq!(est2.version, ver("id/2.1")?);
    assert_eq!(est2.capability_count(), 4);
    assert!(est2.has_capability("compression"));
    assert!(est2.transcript.binds("local-node-a", &upgrade));
    assert_eq!(session.next_round(), 3);
    Ok(())
}

#[test]
fn error_codes_are_distinct_and_empty_peer_rejected() -> Result<(), Box<dyn std::error::Error>> {
    assert!(matches!(
        Negotiation::new(standard_policy()?, "  "),
        Err(NegotiationError::EmptyPeerIdentity)
    ));

    let variants = [
        NegotiationError::MalformedVersion("x".to_owned()),
        NegotiationError::EmptyLocalIdentity,
        NegotiationError::EmptyPeerIdentity,
        NegotiationError::EmptyAllowlist,
        NegotiationError::FloorNotAllowlisted {
            floor: "id/1.0".to_owned(),
        },
        NegotiationError::EmptyCapabilityName,
        NegotiationError::CapabilityClassConflict("signature".to_owned()),
        NegotiationError::IdentityMismatch {
            expected: "a".to_owned(),
            found: "b".to_owned(),
        },
        NegotiationError::StaleRound {
            expected: 0,
            found: 1,
        },
        NegotiationError::NoCommonVersion,
        NegotiationError::VersionBelowFloor {
            best: "id/1.0".to_owned(),
            floor: "id/2.0".to_owned(),
        },
        NegotiationError::RequiredCapabilityMissing("signature".to_owned()),
        NegotiationError::SessionDowngrade("dropped".to_owned()),
        NegotiationError::SessionClosed,
    ];
    let codes: BTreeSet<&str> = variants.iter().map(NegotiationError::code).collect();
    assert_eq!(codes.len(), variants.len());
    assert!(codes.iter().all(|c| !c.is_empty()));
    Ok(())
}
