#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, Negotiation, NegotiationError, NegotiationPolicy, PeerOffer, ProtocolVersion,
    TRANSCRIPT_DOMAIN,
};

fn policy() -> NegotiationPolicy {
    let allowlist: BTreeSet<ProtocolVersion> = ["id/1.0", "id/2.0", "id/2.1"]
        .into_iter()
        .map(|s| ProtocolVersion::parse(s).unwrap())
        .collect();
    let mut caps = BTreeMap::new();
    caps.insert("sig".to_owned(), CapabilityClass::Required);
    caps.insert("opt-a".to_owned(), CapabilityClass::Optional);
    caps.insert("opt-b".to_owned(), CapabilityClass::Optional);
    NegotiationPolicy::new(
        "local-node",
        allowlist,
        ProtocolVersion::parse("id/2.0").unwrap(),
        caps,
    )
    .unwrap()
}

fn offer(peer: &str, round: u64, versions: &[&str], caps: &[&str]) -> PeerOffer {
    PeerOffer {
        peer_identity: peer.to_owned(),
        versions: versions.iter().map(|s| (*s).to_owned()).collect(),
        capabilities: caps.iter().map(|s| (*s).to_owned()).collect(),
        round,
    }
}

#[test]
fn initial_rejection_closes_session_and_pre_eval_errors_keep_round() {
    assert_eq!(
        Negotiation::new(policy(), " ").unwrap_err(),
        NegotiationError::EmptyPeerIdentity
    );

    let mut neg = Negotiation::new(policy(), "peer-a").unwrap();
    assert_eq!(neg.next_round(), 0);

    // Wrong peer, wrong round, and bad version string do not consume round 0.
    assert!(matches!(
        neg.offer(offer("peer-b", 0, &["id/2.0"], &["sig"])),
        Err(NegotiationError::IdentityMismatch { .. })
    ));
    assert!(matches!(
        neg.offer(offer("peer-a", 1, &["id/2.0"], &["sig"])),
        Err(NegotiationError::StaleRound {
            expected: 0,
            found: 1
        })
    ));
    assert!(matches!(
        neg.offer(offer("peer-a", 0, &["bad-ver"], &["sig"])),
        Err(NegotiationError::MalformedVersion(_))
    ));
    assert_eq!(neg.next_round(), 0);
    assert!(!neg.is_closed());

    // Below-floor initial offer consumes round 0 and permanently closes session.
    assert_eq!(
        neg.offer(offer("peer-a", 0, &["id/1.0"], &["sig"]))
            .unwrap_err(),
        NegotiationError::VersionBelowFloor {
            best: "id/1.0".to_owned(),
            floor: "id/2.0".to_owned(),
        }
    );
    assert!(neg.is_closed());
    assert_eq!(neg.next_round(), 1);
    assert_eq!(
        neg.offer(offer("peer-a", 1, &["id/2.1"], &["sig"]))
            .unwrap_err(),
        NegotiationError::SessionClosed
    );
}

#[test]
fn established_session_binds_transcript_accepts_upgrades_and_rejects_downgrades() {
    let mut neg = Negotiation::new(policy(), "peer-a").unwrap();
    let initial = offer("peer-a", 0, &["id/2.0"], &["sig", "opt-a", "unknown-cap"]);
    let est = neg.offer(initial.clone()).unwrap();
    assert_eq!(est.version, ProtocolVersion::parse("id/2.0").unwrap());
    assert!(est.capabilities.contains("sig"));
    assert!(est.capabilities.contains("opt-a"));
    assert!(!est.capabilities.contains("unknown-cap"));

    let bytes = est.transcript.canonical_bytes();
    assert!(bytes.starts_with(TRANSCRIPT_DOMAIN.as_bytes()));
    assert!(est.transcript.binds("local-node", &initial));
    assert!(!est.transcript.binds("other-local", &initial));

    // Renegotiation dropping established optional capability rejects but keeps session alive.
    assert!(matches!(
        neg.offer(offer("peer-a", 1, &["id/2.0"], &["sig"])),
        Err(NegotiationError::SessionDowngrade(_))
    ));
    assert!(!neg.is_closed());
    assert_eq!(
        neg.established().unwrap().version,
        ProtocolVersion::parse("id/2.0").unwrap()
    );

    // Renegotiation upgrading version and adding optional capability succeeds.
    let upgraded = neg
        .offer(offer("peer-a", 2, &["id/2.1"], &["sig", "opt-a", "opt-b"]))
        .unwrap();
    assert_eq!(upgraded.version, ProtocolVersion::parse("id/2.1").unwrap());
    assert!(upgraded.capabilities.contains("opt-b"));

    // Renegotiation lowering version from 2.1 back to 2.0 rejects as SessionDowngrade.
    assert!(matches!(
        neg.offer(offer("peer-a", 3, &["id/2.0"], &["sig", "opt-a", "opt-b"])),
        Err(NegotiationError::SessionDowngrade(_))
    ));

    // Missing required capability or no common version also rejects without closing established session.
    assert_eq!(
        neg.offer(offer("peer-a", 4, &["id/2.1"], &["opt-a"]))
            .unwrap_err(),
        NegotiationError::RequiredCapabilityMissing("sig".to_owned())
    );
    assert_eq!(
        neg.offer(offer("peer-a", 5, &["other/1.0"], &["sig"]))
            .unwrap_err(),
        NegotiationError::NoCommonVersion
    );
    assert_eq!(
        neg.established().unwrap().version,
        ProtocolVersion::parse("id/2.1").unwrap()
    );
}

#[test]
fn cross_family_version_cannot_bypass_floor_via_lexicographic_ordering() {
    let allowlist: BTreeSet<ProtocolVersion> = ["id/2.0", "legacy/0.1"]
        .into_iter()
        .map(|s| ProtocolVersion::parse(s).unwrap())
        .collect();
    let mut caps = BTreeMap::new();
    caps.insert("sig".to_owned(), CapabilityClass::Required);
    let pol = NegotiationPolicy::new(
        "local-node",
        allowlist,
        ProtocolVersion::parse("id/2.0").unwrap(),
        caps,
    )
    .unwrap();

    // Offering only a different family ("legacy" > "id" lexicographically) must not pass.
    let mut neg_only_legacy = Negotiation::new(pol.clone(), "peer-a").unwrap();
    assert_eq!(
        neg_only_legacy
            .offer(offer("peer-a", 0, &["legacy/0.1"], &["sig"]))
            .unwrap_err(),
        NegotiationError::NoCommonVersion
    );

    // Offering both must pick id/2.0 rather than legacy/0.1.
    let mut neg_both = Negotiation::new(pol, "peer-a").unwrap();
    let est = neg_both
        .offer(offer("peer-a", 0, &["legacy/0.1", "id/2.0"], &["sig"]))
        .unwrap();
    assert_eq!(est.version, ProtocolVersion::parse("id/2.0").unwrap());
}

#[test]
fn transcript_binds_rejects_tampered_selected_version_or_capabilities() {
    let mut neg = Negotiation::new(policy(), "peer-a").unwrap();
    let initial = offer("peer-a", 0, &["id/2.0"], &["sig", "opt-a"]);
    let est = neg.offer(initial.clone()).unwrap();
    assert!(est.transcript.binds("local-node", &initial));

    let mut bad_version = est.transcript.clone();
    bad_version.selected_version = "id/1.0".to_owned();
    assert!(!bad_version.binds("local-node", &initial));

    let mut bad_cap = est.transcript.clone();
    bad_cap.selected_capabilities.push("opt-b".to_owned());
    assert!(!bad_cap.binds("local-node", &initial));

    let mut dup_cap = est.transcript.clone();
    dup_cap.selected_capabilities = vec!["sig".to_owned(), "sig".to_owned()];
    assert!(!dup_cap.binds("local-node", &initial));
}
