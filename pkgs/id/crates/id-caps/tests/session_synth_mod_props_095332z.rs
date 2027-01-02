//! Property-based and contract audit tests for `id_caps::session_synth` root
//! primitives (`session_synth/mod.rs`, `095332z`).
//!
//! Covers `ct_eq_32` equivalence and single-bit sensitivity, lowercase-only
//! `hex_encode` / `hex_decode_32` / `hex_decode_64` round-trips and fail-closed
//! rejection, `validate_bounded_label` UTF-8 byte bounds and control/separator
//! rejection, disjoint NUL-terminated domain tags, and error diagnostics.

use std::collections::BTreeSet;

use id_caps::session_synth::{
    COMPOUND_EXFIL_USER_FS_PLUS_HTTP, MAX_PLATFORMS_PER_MANIFEST, MAX_PREFLIGHT_MANIFEST_BYTES,
    MAX_RELEASE_DIGEST_BYTES, MAX_WORLD_ID_BYTES, PREFLIGHT_MANIFEST_DIGEST_DOMAIN,
    PREFLIGHT_MANIFEST_SIGNING_DOMAIN, PREFLIGHT_MEDIA_TYPE, PREFLIGHT_PROTOCOL_VERSION,
    PreflightManifestError, SESSION_BUNDLE_DIGEST_DOMAIN, SESSION_RECEIPT_DIGEST_DOMAIN,
    SESSION_STORAGE_SCOPE_DOMAIN, SessionSynthError, WORLD_PREFLIGHT_SCHEMA_VERSION, ct_eq_32,
    hex_decode_32, hex_decode_64, hex_encode, validate_bounded_label,
};
use id_caps::specialization::DivergenceSeverity;
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `ct_eq_32` is reflexive, symmetric, agrees with `[u8; 32]` equality,
    /// and detects any single-bit flip at any byte index.
    #[test]
    fn prop_ct_eq_32_equivalence_and_single_bit_sensitivity(
        a in prop::array::uniform32(any::<u8>()),
        b in prop::array::uniform32(any::<u8>()),
        flip_idx in 0_usize..32_usize,
        flip_bit in 0_u8..8_u8,
    ) {
        prop_assert!(ct_eq_32(&a, &a));
        prop_assert_eq!(ct_eq_32(&a, &b), ct_eq_32(&b, &a));
        prop_assert_eq!(ct_eq_32(&a, &b), a == b);

        let mut mutated = a;
        mutated[flip_idx] ^= 1_u8 << flip_bit;
        prop_assert!(!ct_eq_32(&a, &mutated));
    }

    /// `hex_encode` produces exact lowercase hex and round-trips through
    /// `hex_decode_32` for arbitrary 32-byte digests.
    #[test]
    fn prop_hex_encode_decode_32_roundtrip(
        bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let encoded = hex_encode(&bytes);
        prop_assert_eq!(encoded.len(), 64);
        prop_assert!(encoded.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(hex_decode_32(&encoded, "digest"), Ok(bytes));
    }

    /// `hex_encode` produces exact lowercase hex and round-trips through
    /// `hex_decode_64` for arbitrary 64-byte signatures.
    #[test]
    fn prop_hex_encode_decode_64_roundtrip(
        lo in prop::array::uniform32(any::<u8>()),
        hi in prop::array::uniform32(any::<u8>()),
    ) {
        let mut sig = [0_u8; 64];
        sig[..32].copy_from_slice(&lo);
        sig[32..].copy_from_slice(&hi);

        let encoded = hex_encode(&sig);
        prop_assert_eq!(encoded.len(), 128);
        prop_assert!(encoded.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(hex_decode_64(&encoded, "signature"), Ok(sig));
    }

    /// `hex_decode_32` and `hex_decode_64` fail closed with `InvalidField` on
    /// uppercase hex letters, wrong lengths, or non-hex ASCII characters.
    #[test]
    fn prop_hex_decode_rejects_uppercase_wrong_len_and_non_hex(
        bytes in prop::array::uniform32(any::<u8>()),
        pos in 0_usize..64_usize,
        bad_ch in prop_oneof![
            Just('A'),
            Just('F'),
            Just('g'),
            Just('z'),
            Just(' '),
            Just('\0'),
            Just('-'),
        ],
    ) {
        let encoded = hex_encode(&bytes);
        let mut tampered: Vec<char> = encoded.chars().collect();
        tampered[pos] = bad_ch;
        let tampered_str: String = tampered.into_iter().collect();

        let res32 = hex_decode_32(&tampered_str, "digest");
        prop_assert!(matches!(
            res32,
            Err(PreflightManifestError::InvalidField { field: "digest", .. })
        ));

        let short_res = hex_decode_32(&encoded[..63], "digest");
        prop_assert!(matches!(
            short_res,
            Err(PreflightManifestError::InvalidField { field: "digest", .. })
        ));

        let long_str = format!("{encoded}0");
        let long_res = hex_decode_32(&long_str, "digest");
        prop_assert!(matches!(
            long_res,
            Err(PreflightManifestError::InvalidField { field: "digest", .. })
        ));

        let sig_bad = format!("{tampered_str}{encoded}");
        let res64 = hex_decode_64(&sig_bad, "signature");
        prop_assert!(matches!(
            res64,
            Err(PreflightManifestError::InvalidField { field: "signature", .. })
        ));
    }

    /// `validate_bounded_label` accepts trimmed printable labels within
    /// `max_bytes` and rejects leading/trailing whitespace, over-length byte
    /// strings, control characters, and Unicode line/paragraph separators.
    #[test]
    fn prop_validate_bounded_label_bounds_and_control_rejection(
        core in "[a-zA-Z0-9._-]{1,32}",
        ws in prop_oneof![Just(" "), Just("\t")],
        ctrl in prop_oneof![
            Just('\0'),
            Just('\n'),
            Just('\r'),
            Just('\x1f'),
            Just('\x7f'),
            Just('\u{2028}'),
            Just('\u{2029}'),
        ],
    ) {
        prop_assert_eq!(validate_bounded_label(&core, "world_id", core.len()), Ok(()));

        if core.len() > 1 {
            let over = validate_bounded_label(&core, "world_id", core.len() - 1);
            prop_assert!(matches!(
                over,
                Err(PreflightManifestError::InvalidField { field: "world_id", .. })
            ));
        }

        let leading = format!("{ws}{core}");
        prop_assert!(matches!(
            validate_bounded_label(&leading, "world_id", leading.len() + 8),
            Err(PreflightManifestError::InvalidField { field: "world_id", .. })
        ));

        let trailing = format!("{core}{ws}");
        prop_assert!(matches!(
            validate_bounded_label(&trailing, "world_id", trailing.len() + 8),
            Err(PreflightManifestError::InvalidField { field: "world_id", .. })
        ));

        let with_ctrl = format!("{core}{ctrl}x");
        prop_assert!(matches!(
            validate_bounded_label(&with_ctrl, "world_id", with_ctrl.len() + 8),
            Err(PreflightManifestError::InvalidField { field: "world_id", .. })
        ));
    }
}

#[test]
fn validate_bounded_label_enforces_utf8_byte_length_and_non_empty() {
    assert!(matches!(
        validate_bounded_label("", "world_id", 16),
        Err(PreflightManifestError::InvalidField { field: "world_id", .. })
    ));
    assert!(matches!(
        validate_bounded_label("   ", "world_id", 16),
        Err(PreflightManifestError::InvalidField { field: "world_id", .. })
    ));

    // Each 'é' is 2 UTF-8 bytes: 3 chars == 6 bytes.
    let multi_byte = "\u{00e9}\u{00e9}\u{00e9}";
    assert_eq!(multi_byte.chars().count(), 3);
    assert_eq!(multi_byte.len(), 6);
    assert_eq!(validate_bounded_label(multi_byte, "world_id", 6), Ok(()));
    assert!(matches!(
        validate_bounded_label(multi_byte, "world_id", 5),
        Err(PreflightManifestError::InvalidField { field: "world_id", .. })
    ));
}

#[test]
fn session_synth_domain_tags_disjoint_nul_terminated_and_constants_pinned() {
    let domains: [&[u8]; 5] = [
        PREFLIGHT_MANIFEST_DIGEST_DOMAIN,
        PREFLIGHT_MANIFEST_SIGNING_DOMAIN,
        SESSION_BUNDLE_DIGEST_DOMAIN,
        SESSION_RECEIPT_DIGEST_DOMAIN,
        SESSION_STORAGE_SCOPE_DOMAIN,
    ];
    let mut unique = BTreeSet::new();
    for tag in domains {
        assert!(!tag.is_empty());
        assert_eq!(tag.last().copied(), Some(0_u8));
        assert!(unique.insert(tag));
    }
    assert_eq!(unique.len(), 5);

    assert_eq!(WORLD_PREFLIGHT_SCHEMA_VERSION, 1);
    assert_eq!(PREFLIGHT_PROTOCOL_VERSION, 1);
    assert_eq!(PREFLIGHT_MEDIA_TYPE, "application/vnd.id.preflight+json; version=1");
    assert_eq!(MAX_PREFLIGHT_MANIFEST_BYTES, 256 * 1024);
    assert_eq!(MAX_PLATFORMS_PER_MANIFEST, 32);
    assert_eq!(MAX_WORLD_ID_BYTES, 128);
    assert_eq!(MAX_RELEASE_DIGEST_BYTES, 128);
    assert_eq!(
        COMPOUND_EXFIL_USER_FS_PLUS_HTTP,
        "compound.exfiltration.user_fs_plus_http"
    );
}

#[test]
fn error_display_and_from_conversion_contract() {
    let manifest_err = PreflightManifestError::HighestDivergenceMismatch {
        claimed: DivergenceSeverity::CosmeticOnly,
        expected: DivergenceSeverity::RulesDivergent,
    };
    let manifest_msg = format!("{manifest_err}");
    assert!(manifest_msg.contains("cosmetic-only"));
    assert!(manifest_msg.contains("rules-divergent"));

    let wrapped = SessionSynthError::from(manifest_err.clone());
    assert_eq!(wrapped, SessionSynthError::InvalidManifest(manifest_err));
    assert!(format!("{wrapped}").contains("invalid preflight manifest"));

    let purity_err = SessionSynthError::PurityCeilingExceeded {
        declared: PurityLevel::Pure,
        derived: PurityLevel::Impure,
    };
    let purity_msg = format!("{purity_err}");
    assert!(purity_msg.contains(PurityLevel::Pure.wire_name()));
    assert!(purity_msg.contains(PurityLevel::Impure.wire_name()));
}
