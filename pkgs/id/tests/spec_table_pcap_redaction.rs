//! Spec-derived test table: `pcap_redaction` commitment/opening, Debug
//! secret redaction, DSSEv1 PAE framing, and `ReplayProfile` gap matrix.
//!
//! Workstream: #20793 (Epic #20785).
//! Source contract: `pkgs/id/crates/id-core/src/pcap_redaction.rs:30-435`.
//!
//! Coverage statement:
//! - Covered: `REDACT_DOMAIN`, `PHASE_RECEIPT_PAYLOAD_TYPE`, `SALT_LEN`,
//!   `SecretInput` / `FieldSalt` / `RedactionSentinel` commitment determinism,
//!   opening verification (matching vs wrong salt vs wrong plaintext), Debug
//!   secret non-leakage, `pae` and `phase_receipt_signing_bytes` exact DSSEv1
//!   framing, and `ReplayProfile::gaps` / `replay_gaps` fixed-order matrix.
//! - Not covered: CBOR wire serde round-trip of `SentinelWire`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::pcap_redaction::{
    FieldSalt, PHASE_RECEIPT_PAYLOAD_TYPE, REDACT_DOMAIN, RedactionSentinel, ReplayGap,
    ReplayProfile, SALT_LEN, SecretInput, pae, phase_receipt_signing_bytes,
};

#[test]
fn spec_table_pcap_redaction_commitment_opening_and_debug_safety() {
    assert_eq!(REDACT_DOMAIN, b"id-pcap-redact-v1");
    assert_eq!(SALT_LEN, 32);

    let secret_bytes = b"super-secret-token-xyz".to_vec();
    let secret = SecretInput::new(secret_bytes.clone());
    assert_eq!(secret.len(), secret_bytes.len());
    assert!(!secret.is_empty());
    assert_eq!(secret.expose(), secret_bytes.as_slice());

    let salt_a = FieldSalt::from_bytes([0x11u8; SALT_LEN]);
    let salt_b = FieldSalt::from_bytes([0x22u8; SALT_LEN]);

    let s1 = RedactionSentinel::commit(&secret, &salt_a);
    let s2 = RedactionSentinel::commit(&secret, &salt_a);
    let s_other_salt = RedactionSentinel::commit(&secret, &salt_b);

    assert_eq!(s1.commitment(), s2.commitment());
    assert_ne!(s1.commitment(), s_other_salt.commitment());
    assert_eq!(s1.byte_len(), secret_bytes.len() as u64);

    assert!(s1.opens_to(&salt_a, &secret_bytes));
    assert!(!s1.opens_to(&salt_b, &secret_bytes));
    assert!(!s1.opens_to(&salt_a, b"wrong-plaintext"));

    // Debug formatting must never leak secret bytes.
    let dbg_secret = format!("{secret:?}");
    assert!(!dbg_secret.contains("super-secret-token-xyz"));
    let dbg_salt = format!("{salt_a:?}");
    assert!(!dbg_salt.contains("11111111"));
}

#[test]
fn spec_table_pcap_redaction_dsse_pae_framing() {
    let table: [(&str, &str, &[u8], &[u8]); 3] = [
        ("empty_payload", "text/plain", b"", b"DSSEv1 10 text/plain 0 "),
        (
            "hello_world",
            "application/json",
            b"{}",
            b"DSSEv1 16 application/json 2 {}",
        ),
        (
            "phase_receipt",
            PHASE_RECEIPT_PAYLOAD_TYPE,
            b"abc",
            b"DSSEv1 38 application/vnd.id.pcap-receipt.v1+cbor 3 abc",
        ),
    ];

    for (label, ptype, payload, expected) in table {
        assert_eq!(pae(ptype, payload), expected, "{label}: pae");
    }

    assert_eq!(
        phase_receipt_signing_bytes(b"abc"),
        pae(PHASE_RECEIPT_PAYLOAD_TYPE, b"abc")
    );
}

#[test]
fn spec_table_pcap_redaction_replay_profile_gap_matrix() {
    let clean = ReplayProfile {
        nan_canonicalization: true,
        fuel_ceiling: Some(1_000_000),
        source_date_epoch: Some(1_700_000_000),
    };
    assert!(clean.gaps().is_empty());
    assert!(clean.replay_gaps(&clean).is_empty());

    // Fixed gap ordering when all three invariants are missing.
    let all_missing = ReplayProfile {
        nan_canonicalization: false,
        fuel_ceiling: None,
        source_date_epoch: None,
    };
    assert_eq!(
        all_missing.gaps(),
        vec![
            ReplayGap::NanNotCanonicalized,
            ReplayGap::NoFuelCeiling,
            ReplayGap::SourceDateEpochUnpinned,
        ]
    );

    // Zero fuel ceiling counts as NoFuelCeiling.
    let zero_fuel = ReplayProfile {
        nan_canonicalization: true,
        fuel_ceiling: Some(0),
        source_date_epoch: Some(1_700_000_000),
    };
    assert_eq!(zero_fuel.gaps(), vec![ReplayGap::NoFuelCeiling]);

    // Cross-run mismatches report both fuel and epoch disagreement.
    let other_pinned = ReplayProfile {
        nan_canonicalization: true,
        fuel_ceiling: Some(2_000_000),
        source_date_epoch: Some(1_800_000_000),
    };
    assert_eq!(
        clean.replay_gaps(&other_pinned),
        vec![
            ReplayGap::FuelCeilingMismatch {
                original: 1_000_000,
                replay: 2_000_000,
            },
            ReplayGap::SourceDateEpochMismatch {
                original: 1_700_000_000,
                replay: 1_800_000_000,
            },
        ]
    );
}
