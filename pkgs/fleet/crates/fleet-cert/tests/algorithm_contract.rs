#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::algorithm::{
    AlgorithmId, CLASSICAL_ALGORITHMS, DEFAULT_ALGORITHMS, check_ca_policy, parse_algorithm_list,
    registry,
};

#[test]
fn algorithm_registry_and_classification() {
    let reg = registry();
    assert_eq!(reg.len(), 9);
    assert!(!DEFAULT_ALGORITHMS.is_empty());
    assert!(!CLASSICAL_ALGORITHMS.is_empty());

    assert!(AlgorithmId::MlDsa44.is_post_quantum());
    assert!(!AlgorithmId::MlDsa44.is_classical());
    assert!(AlgorithmId::Ed25519.is_classical());
    assert!(!AlgorithmId::Ed25519.is_post_quantum());
    assert!(AlgorithmId::Ed25519.is_supported());

    // Sugar slice (2026-12-14): the ML-DSA tiers and P-384 are
    // supported; RSA-8192 is the explicit unsupported row.
    assert!(AlgorithmId::MlDsa65.is_post_quantum());
    assert!(AlgorithmId::MlDsa87.is_post_quantum());
    assert!(AlgorithmId::MlDsa65.is_supported());
    assert!(AlgorithmId::MlDsa87.is_supported());
    assert!(AlgorithmId::P384.is_classical());
    assert!(AlgorithmId::P384.is_supported());
    assert!(!AlgorithmId::Rsa8192.is_supported());
    assert!(check_ca_policy(&[AlgorithmId::Rsa8192], true).is_err());

    let (parsed, _) = AlgorithmId::parse("ed25519").unwrap();
    assert_eq!(parsed, AlgorithmId::Ed25519);
    assert_eq!(parsed.name(), "ed25519");
    assert!(!parsed.display_name().is_empty());
    assert!(AlgorithmId::parse("bogus-algo").is_err());
}

#[test]
fn algorithm_list_and_ca_policy_checks() {
    let (list, _) = parse_algorithm_list("ed25519,p256").unwrap();
    assert_eq!(list, vec![AlgorithmId::Ed25519, AlgorithmId::P256]);
    check_ca_policy(&list, false).unwrap();

    // Legacy RSA-2048 is blocked for CA use unless explicitly allowed.
    assert!(check_ca_policy(&[AlgorithmId::Rsa2048], false).is_err());
    check_ca_policy(&[AlgorithmId::Rsa2048], true).unwrap();
}
