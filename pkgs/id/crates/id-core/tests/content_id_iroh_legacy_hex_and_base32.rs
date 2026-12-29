#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::content_id::{
    ContentTextForm, IROH_BASE32_LEN, IROH_HEX_LEN, IROH_PROFILE, format_content_text,
    parse_content_text, raw_content_id,
};
use id_core::id_shape::{ContentId, ParsePolicy};

#[test]
fn iroh_legacy_hex_roundtrips_and_base32_zero_parses_in_both_cases() {
    let id = raw_content_id(b"iroh-legacy-hex");
    let hex_text = format_content_text(&id, ContentTextForm::IrohLegacy).unwrap();
    assert_eq!(hex_text.len(), IROH_HEX_LEN);
    assert_eq!(
        parse_content_text(&hex_text, ContentTextForm::IrohLegacy, ParsePolicy::ALL),
        Ok(id)
    );

    let zero_id = ContentId::new(IROH_PROFILE, [0u8; 32]);
    let zero_b32_lower = "a".repeat(IROH_BASE32_LEN);
    let zero_b32_upper = "A".repeat(IROH_BASE32_LEN);
    assert_eq!(
        parse_content_text(
            &zero_b32_lower,
            ContentTextForm::IrohLegacy,
            ParsePolicy::ALL
        ),
        Ok(zero_id)
    );
    assert_eq!(
        parse_content_text(
            &zero_b32_upper,
            ContentTextForm::IrohLegacy,
            ParsePolicy::ALL
        ),
        Ok(zero_id)
    );
}

#[test]
fn iroh_legacy_rejects_wrong_lengths_and_bad_characters_without_panicking() {
    for bad in [
        "".to_owned(),
        "a".repeat(10),
        "a".repeat(51),
        "a".repeat(53),
        "a".repeat(63),
        "a".repeat(65),
        "z".repeat(64),
        "!".repeat(52),
    ] {
        let err =
            parse_content_text(&bad, ContentTextForm::IrohLegacy, ParsePolicy::ALL).unwrap_err();
        assert_eq!(
            err.class(),
            "malformed",
            "bad input len={} must be malformed",
            bad.len()
        );
    }
}
