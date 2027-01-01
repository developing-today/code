//! Offline-replay adversarial tests for `id_core::recovery_codes` (#5888, #20411).
//!
//! Covers cross-slot replay isolation, cross-identity single-bit-flip rejection,
//! top-4-bit entropy malleability collapse, commitment tamper rejection,
//! Crockford lookalike vs. non-ASCII homoglyph fail-closed parsing, secret
//! redaction in error/debug output, and deterministic offline replay stability.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_core::recovery_codes::{
    GeneratedRecoveryCodes, RECOVERY_CODE_LEN, RECOVERY_KEY_INFO, RECOVERY_SEED_LEN,
    RECOVERY_SLOT_COUNT, RecoveryCode, RecoveryCodeError, RecoveryCommitment, RecoverySeed,
    RecoverySlot,
};

fn fixed_identity() -> [u8; 32] {
    std::array::from_fn(|i| u8::try_from(i).unwrap())
}

fn fixed_entropy() -> [u8; RECOVERY_SEED_LEN] {
    std::array::from_fn(|i| u8::try_from(i).unwrap())
}

fn decode_hex_32(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64);
    std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
}

#[test]
fn cross_slot_replay_matrix_rejects_every_off_diagonal_slot() {
    let identity = [0x42u8; 32];
    let shared_entropy = [
        0x09u8, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e, 0x6f, 0x70, 0x81, 0x92, 0xa3, 0xb4, 0xc5,
    ];
    // Current contract (src/recovery_codes.rs): the slot enters only at
    // HKDF/commitment derivation; a code's seed is exactly its entropy.
    // Identical per-slot entropy would therefore make every slot's code
    // the *same* code, and no implementation could reject it against a
    // commitment re-derived from that same seed for the target slot.
    // Generated sets use distinct entropy per slot (as `generate` does),
    // so derive each slot's entropy from the shared base plus its index.
    let set = GeneratedRecoveryCodes::from_entropy(&identity, |slot| {
        let mut entropy = shared_entropy;
        entropy[RECOVERY_SEED_LEN - 1] = entropy[RECOVERY_SEED_LEN - 1].wrapping_add(slot.index());
        entropy
    });

    let mut unique_commitments = HashSet::new();
    let mut unique_pks = HashSet::new();
    for slot in RecoverySlot::all() {
        let idx = usize::from(slot.index());
        assert!(unique_commitments.insert(set.commitments()[idx]));
        let pk = set.code(slot).seed().public_key(&identity, slot);
        assert!(unique_pks.insert(*pk.as_bytes()));
    }
    assert_eq!(unique_commitments.len(), RECOVERY_SLOT_COUNT);
    assert_eq!(unique_pks.len(), RECOVERY_SLOT_COUNT);

    for code_slot in RecoverySlot::all() {
        let code = set.code(code_slot);
        for target_slot in RecoverySlot::all() {
            let target_commitment = &set.commitments()[usize::from(target_slot.index())];
            assert_eq!(
                code.matches(&identity, target_slot, target_commitment),
                code_slot == target_slot,
                "code from slot {} vs target slot {}",
                code_slot.index(),
                target_slot.index()
            );
        }
    }
}

#[test]
fn cross_identity_single_bit_flip_replay_rejected_across_all_32_bytes() {
    let identity = fixed_identity();
    let slot = RecoverySlot::new(4).unwrap();
    let seed = RecoverySeed::from_entropy(fixed_entropy());
    let code = seed.to_code();
    let commitment = seed.commitment(&identity, slot);
    assert!(code.matches(&identity, slot, &commitment));

    for byte_idx in 0..32 {
        for mask in [0x01u8, 0x80u8] {
            let mut altered = identity;
            altered[byte_idx] ^= mask;
            assert!(
                !code.matches(&altered, slot, &commitment),
                "replayed code unexpectedly opened commitment after bit flip at byte {byte_idx} mask {mask:#04x}"
            );
            assert_ne!(seed.commitment(&altered, slot), commitment);
        }
    }
}

#[test]
fn high_nibble_entropy_malleability_collapses_to_single_canonical_seed_and_commitment() {
    let identity = [0x99u8; 32];
    let slot = RecoverySlot::new(6).unwrap();
    let mut base_entropy = [
        0x0au8, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc,
    ];
    base_entropy[0] &= 0x0f;

    let canonical_seed = RecoverySeed::from_entropy(base_entropy);
    let canonical_code = canonical_seed.to_code();
    let canonical_sk = canonical_seed.signing_key(&identity, slot).to_bytes();
    let canonical_pk = *canonical_seed.public_key(&identity, slot).as_bytes();
    let canonical_commitment = canonical_seed.commitment(&identity, slot);

    for high_nibble in 0u8..16 {
        let mut malleable = base_entropy;
        malleable[0] = (high_nibble << 4) | (base_entropy[0] & 0x0f);
        let derived = RecoverySeed::from_entropy(malleable);
        assert_eq!(derived.as_bytes()[0] & 0xf0, 0);
        assert_eq!(derived.as_bytes(), canonical_seed.as_bytes());
        assert_eq!(derived.to_code().canonical(), canonical_code.canonical());
        assert_eq!(
            derived.to_code().printed().as_str(),
            canonical_code.printed().as_str()
        );
        assert_eq!(
            derived.signing_key(&identity, slot).to_bytes(),
            canonical_sk
        );
        assert_eq!(
            *derived.public_key(&identity, slot).as_bytes(),
            canonical_pk
        );
        assert_eq!(derived.commitment(&identity, slot), canonical_commitment);
    }
}

#[test]
fn offline_commitment_tamper_single_byte_flip_rejected_at_every_position() {
    let identity = fixed_identity();
    let slot = RecoverySlot::new(2).unwrap();
    let seed = RecoverySeed::from_entropy(fixed_entropy());
    let code = seed.to_code();
    let pk = seed.public_key(&identity, slot);
    let commitment = seed.commitment(&identity, slot);
    assert_eq!(RecoveryCommitment::of_public_key(&pk), commitment);
    assert!(code.matches(&identity, slot, &commitment));

    for byte_idx in 0..32 {
        for mask in [0x01u8, 0x80u8] {
            let mut tampered = commitment.0;
            tampered[byte_idx] ^= mask;
            assert!(
                !code.matches(&identity, slot, &RecoveryCommitment(tampered)),
                "tampered commitment unexpectedly matched at byte {byte_idx} mask {mask:#04x}"
            );
        }
    }
}

#[test]
fn normalisation_adversarial_lookalikes_homoglyphs_and_control_chars_fail_closed() {
    let identity = fixed_identity();
    let slot = RecoverySlot::new(0).unwrap();
    let canonical = RecoveryCode::parse("0082-0C20-A1G7-104G-M2RC").unwrap();
    let commitment = canonical.seed().commitment(&identity, slot);

    for equivalent in [
        "oo82-oc2o-aig7-lo4g-m2rc",
        "OO82 OC2O AIG7 LO4G M2RC",
        "  --0082--0c20  a1g7-104g-m2rc--  ",
        "00820C20A1G7104GM2RC",
    ] {
        let parsed = RecoveryCode::parse(equivalent).unwrap();
        assert_eq!(parsed, canonical);
        assert_eq!(parsed.canonical().len(), RECOVERY_CODE_LEN);
        assert!(parsed.matches(&identity, slot, &commitment));
    }

    for (adversarial, expected_pos) in [
        ("U082-0C20-A1G7-104G-M2RC", 1),
        ("0082-uC20-A1G7-104G-M2RC", 6),
        ("0082-0C20-A1G7-104G-M2R\u{041E}", 24),
        ("0082-0C20-A1G7-104G-M2R\u{0406}", 24),
        ("\u{FF10}082-0C20-A1G7-104G-M2RC", 1),
        ("0082\u{00A0}0C20-A1G7-104G-M2RC", 5),
        ("0082\u{2013}0C20-A1G7-104G-M2RC", 5),
        ("0082\00C20-A1G7-104G-M2RC", 5),
        ("0082\r0C20-A1G7-104G-M2RC", 5),
        ("0082\n0C20-A1G7-104G-M2RC", 5),
    ] {
        let err = RecoveryCode::parse(adversarial).unwrap_err();
        assert_eq!(
            err,
            RecoveryCodeError::InvalidCharacter {
                position: expected_pos
            }
        );
    }

    assert_eq!(
        RecoveryCode::parse("---- ---- ---- ---- ----").unwrap_err(),
        RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 0,
        }
    );
    assert_eq!(
        RecoveryCode::parse("0082-0C20-A1G7-104G-M2R").unwrap_err(),
        RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 19,
        }
    );
    assert_eq!(
        RecoveryCode::parse("0082-0C20-A1G7-104G-M2RC0").unwrap_err(),
        RecoveryCodeError::WrongLength {
            expected: RECOVERY_CODE_LEN,
            found: 21,
        }
    );
}

#[test]
fn error_display_and_debug_redact_secret_code_and_seed_material() {
    let identity = [0x11u8; 32];
    let set = GeneratedRecoveryCodes::from_entropy(&identity, |slot| {
        [slot.index() | 0x20; RECOVERY_SEED_LEN]
    });
    let slot = RecoverySlot::new(5).unwrap();
    let code = set.code(slot);
    let seed = code.seed();

    let seed_dbg = format!("{seed:?}");
    let code_dbg = format!("{code:?}");
    let set_dbg = format!("{set:?}");
    assert!(seed_dbg.contains("redacted"));
    assert!(code_dbg.contains("redacted"));
    assert!(set_dbg.contains("redacted"));
    assert!(!code_dbg.contains(code.canonical()));
    assert!(!set_dbg.contains(code.canonical()));

    let bad_err = RecoveryCode::parse("0082-0C20-A1G7-104G-M2R!").unwrap_err();
    let bad_display = format!("{bad_err}");
    let bad_debug = format!("{bad_err:?}");
    assert!(!bad_display.contains("0082"));
    assert!(!bad_display.contains('!'));
    assert!(!bad_debug.contains("0082"));
    assert!(!bad_debug.contains('!'));
}

#[test]
fn slot_bounds_and_deterministic_offline_replay_stability() {
    let slots: Vec<RecoverySlot> = RecoverySlot::all().collect();
    assert_eq!(slots.len(), RECOVERY_SLOT_COUNT);
    for (idx, slot) in slots.iter().enumerate() {
        assert_eq!(usize::from(slot.index()), idx);
        assert_eq!(
            slot.label(),
            format!("Code {} of {}", idx + 1, RECOVERY_SLOT_COUNT)
        );
    }

    for invalid in [10u8, 11, 127, u8::MAX] {
        assert_eq!(
            RecoverySlot::new(invalid).unwrap_err(),
            RecoveryCodeError::SlotOutOfRange(invalid)
        );
    }

    let identity = [0x7eu8; 32];
    let first = GeneratedRecoveryCodes::from_entropy(&identity, |s| {
        [s.index().wrapping_mul(17); RECOVERY_SEED_LEN]
    });
    let second = GeneratedRecoveryCodes::from_entropy(&identity, |s| {
        [s.index().wrapping_mul(17); RECOVERY_SEED_LEN]
    });
    assert_eq!(first.commitments(), second.commitments());
    for slot in RecoverySlot::all() {
        assert_eq!(first.code(slot).canonical(), second.code(slot).canonical());
        assert_eq!(
            first
                .code(slot)
                .seed()
                .signing_key(&identity, slot)
                .to_bytes(),
            second
                .code(slot)
                .seed()
                .signing_key(&identity, slot)
                .to_bytes()
        );
    }
}

#[test]
fn published_5888_interoperability_vector_pins_offline_commitment_and_cross_slot_isolation() {
    assert_eq!(RECOVERY_KEY_INFO, b"id-recovery-key-v1");

    let identity = fixed_identity();
    let slot0 = RecoverySlot::new(0).unwrap();
    let expected_commitment = RecoveryCommitment(decode_hex_32(
        "1177777cf67e33ed69e0746c5569f0a8638d3e4ac661bffc225889c7f8407163",
    ));

    let parsed = RecoveryCode::parse("0082-0C20-A1G7-104G-M2RC").unwrap();
    assert_eq!(
        parsed.seed().as_bytes(),
        RecoverySeed::from_entropy(fixed_entropy()).as_bytes()
    );
    assert!(parsed.matches(&identity, slot0, &expected_commitment));

    for other in RecoverySlot::all().skip(1) {
        assert!(!parsed.matches(&identity, other, &expected_commitment));
        assert_ne!(
            parsed.seed().commitment(&identity, other),
            expected_commitment
        );
    }
}
