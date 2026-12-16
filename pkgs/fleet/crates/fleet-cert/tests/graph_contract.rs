#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::algorithm::AlgorithmId;
use fleet_cert::graph::{CrossSigningMode, GraphPolicy};

#[test]
fn cross_signing_mode_parse_and_flags() {
    for mode in [
        CrossSigningMode::None,
        CrossSigningMode::RootsOnly,
        CrossSigningMode::IssuersDirect,
        CrossSigningMode::Both,
    ] {
        assert_eq!(CrossSigningMode::parse(mode.as_str()).unwrap(), mode);
    }
    assert!(CrossSigningMode::parse("invalid-mode").is_err());

    assert!(!CrossSigningMode::None.root_level_active());
    assert!(!CrossSigningMode::None.issuer_level_active());
    assert!(CrossSigningMode::RootsOnly.root_level_active());
    assert!(!CrossSigningMode::RootsOnly.issuer_level_active());
    assert!(!CrossSigningMode::IssuersDirect.root_level_active());
    assert!(CrossSigningMode::IssuersDirect.issuer_level_active());
    assert!(CrossSigningMode::Both.root_level_active());
    assert!(CrossSigningMode::Both.issuer_level_active());
}

#[test]
fn graph_policy_forbids_pq_to_classical_cross_signing() {
    let policy = GraphPolicy::spec_default();
    assert!(!policy.root_allows(AlgorithmId::MlDsa44, AlgorithmId::Ed25519));
    assert!(!policy.issuer_allows(AlgorithmId::MlDsa44, AlgorithmId::P256));

    let _root_signers = policy.root_signers_for(AlgorithmId::MlDsa44);
    let _issuer_signers = policy.issuer_signers_for(AlgorithmId::Ed25519);

    let algos = [AlgorithmId::Ed25519, AlgorithmId::P256];
    let count_none = policy.expected_root_certificates(&algos, CrossSigningMode::None);
    let count_roots = policy.expected_root_certificates(&algos, CrossSigningMode::RootsOnly);
    assert_eq!(count_none, 2);
    assert!(count_roots >= count_none);
}
