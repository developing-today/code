//! Spec-derived test table: Recovery codes & slot commitments (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/recovery_codes.rs` (#5888 s3, #20411).
//!
//! - `RECOVERY_SLOT_COUNT = 10`, `RECOVERY_CODE_LEN = 20`,
//!   `RECOVERY_SEED_LEN = 13`, `RECOVERY_KEY_INFO = b"id-recovery-key-v1"`.
//! - `RecoverySlot::new` admits `0..=9` and rejects `>= 10` with
//!   `RecoveryCodeError::SlotOutOfRange(index)`; `label()` formats `"Code N of 10"`.
//! - `RecoveryCode::parse` strips ASCII spaces and `-`, uppercases ASCII, folds
//!   `I`/`L` -> `1` and `O` -> `0`, rejects any other character (including `U`
//!   and non-ASCII) with `InvalidCharacter { position }` (1-based in input as
//!   typed), and rejects lengths != 20 with `WrongLength { expected: 20, found }`.
//! - `RecoverySeed::from_entropy` clears the top 4 bits of byte 0 (`&= 0x0f`),
//!   preserving an exact 100-bit bijection with `RecoveryCode` (`to_code` /
//!   `from_code`).
//! - `Debug` output for `RecoverySeed`, `RecoveryCode`, and
//!   `GeneratedRecoveryCodes` redacts secret material.
//! - `RecoveryCode::matches` binds to both `identity_id_raw` and `slot`: a code
//!   never matches a different slot or a different identity.
//!
//! Coverage statement: covers constants, `RecoverySlot` boundaries/labels,
//! `RecoveryCode::parse` normalization and error tables, `printed()` formatting,
//! 100-bit seed masking and bijection, `Debug` redaction, and deterministic
//! `GeneratedRecoveryCodes::from_entropy` slot/identity commitment isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::recovery_codes::{
    GeneratedRecoveryCodes, RECOVERY_CODE_LEN, RECOVERY_KEY_INFO, RECOVERY_SEED_LEN,
    RECOVERY_SLOT_COUNT, RecoveryCode, RecoveryCodeError, RecoverySeed, RecoverySlot,
};

#[test]
fn recovery_slot_bounds_and_labels_table() {
    assert_eq!(RECOVERY_SLOT_COUNT, 10);
    assert_eq!(RECOVERY_CODE_LEN, 20);
    assert_eq!(RECOVERY_SEED_LEN, 13);
    assert_eq!(RECOVERY_KEY_INFO, b"id-recovery-key-v1");

    let all: Vec<RecoverySlot> = RecoverySlot::all().collect();
    assert_eq!(all.len(), 10);

    for idx in 0u8..10 {
        let slot = RecoverySlot::new(idx).expect("valid slot 0..=9");
        assert_eq!(slot.index(), idx);
        assert_eq!(all[usize::from(idx)], slot);
        assert_eq!(slot.label(), format!("Code {} of 10", idx + 1));
    }

    for bad in [10u8, 11, 255] {
        assert_eq!(
            RecoverySlot::new(bad),
            Err(RecoveryCodeError::SlotOutOfRange(bad))
        );
    }
}

#[test]
fn recovery_code_parse_normalization_and_error_table() {
    let valid_rows: &[(&str, &str, &str, &str)] = &[
        (
            "00000000000000000000",
            "00000000000000000000",
            "0000-0000-0000-0000-0000",
            "canonical all-zero code",
        ),
        (
            "iloo-ILOO-0123-4567-89ab",
            "110011000123456789AB",
            "1100-1100-0123-4567-89AB",
            "case fold, I/L->1, O->0, dash strip",
        ),
        (
            "  zzzz - zzzz  zzzz-zzzz zzzz ",
            "ZZZZZZZZZZZZZZZZZZZZ",
            "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ",
            "mixed spaces and dashes stripped",
        ),
    ];

    for &(input, exp_canonical, exp_printed, note) in valid_rows {
        let parsed = RecoveryCode::parse(input).expect(note);
        assert_eq!(parsed.canonical(), exp_canonical, "{note}: canonical");
        assert_eq!(parsed.printed().as_str(), exp_printed, "{note}: printed");
        assert_eq!(format!("{parsed:?}"), "RecoveryCode(<redacted>)");
    }

    let invalid_rows: &[(&str, RecoveryCodeError, &str)] = &[
        (
            "",
            RecoveryCodeError::WrongLength {
                expected: 20,
                found: 0,
            },
            "empty input",
        ),
        (
            "0000-0000-0000-0000-000",
            RecoveryCodeError::WrongLength {
                expected: 20,
                found: 19,
            },
            "19 symbols after separator removal",
        ),
        (
            "000000000000000000000",
            RecoveryCodeError::WrongLength {
                expected: 20,
                found: 21,
            },
            "21 symbols",
        ),
        (
            "0000U000000000000000",
            RecoveryCodeError::InvalidCharacter { position: 5 },
            "Crockford excluded letter U at 1-based position 5",
        ),
        (
            "0000-0000_0000-0000-0000",
            RecoveryCodeError::InvalidCharacter { position: 10 },
            "underscore rejected with 1-based position counting separators",
        ),
    ];

    for (input, expected, note) in invalid_rows {
        assert_eq!(RecoveryCode::parse(input), Err(expected.clone()), "{note}");
    }
}

#[test]
fn recovery_seed_masking_bijection_and_commitment_isolation_table() {
    // Top 4 bits of byte 0 are cleared so 0xff..ff maps to 0x0f..ff (all Z in Crockford base32).
    let max_seed = RecoverySeed::from_entropy([0xff; RECOVERY_SEED_LEN]);
    assert_eq!(max_seed.as_bytes()[0], 0x0f);
    assert_eq!(format!("{max_seed:?}"), "RecoverySeed(<redacted>)");
    let max_code = max_seed.to_code();
    assert_eq!(max_code.canonical(), "ZZZZZZZZZZZZZZZZZZZZ");
    assert_eq!(
        RecoverySeed::from_code(&max_code).as_bytes(),
        max_seed.as_bytes()
    );

    let zero_seed = RecoverySeed::from_entropy([0x00; RECOVERY_SEED_LEN]);
    assert_eq!(zero_seed.to_code().canonical(), "00000000000000000000");

    // Deterministic set generation with injected entropy: slot & identity isolation.
    let id_a = [0x11u8; 32];
    let id_b = [0x22u8; 32];
    let set = GeneratedRecoveryCodes::from_entropy(&id_a, |slot| {
        let mut buf = [0u8; RECOVERY_SEED_LEN];
        buf[12] = slot.index();
        buf
    });
    assert!(format!("{set:?}").contains("<redacted>"));

    let slot0 = RecoverySlot::new(0).expect("slot 0");
    let slot1 = RecoverySlot::new(1).expect("slot 1");
    let c0 = set.code(slot0);
    let commit0 = &set.commitments()[0];
    let commit1 = &set.commitments()[1];

    assert!(
        c0.matches(&id_a, slot0, commit0),
        "exact identity and slot must match"
    );
    assert!(
        !c0.matches(&id_a, slot1, commit0),
        "wrong slot must not match"
    );
    assert!(
        !c0.matches(&id_a, slot0, commit1),
        "wrong commitment must not match"
    );
    assert!(
        !c0.matches(&id_b, slot0, commit0),
        "wrong identity must not match"
    );
}
