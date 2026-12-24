//! Public label validation uses inclusive UTF-8 byte ceilings.

use id_caps::session_synth::{PreflightManifestError, validate_bounded_label};

#[test]
fn label_limit_counts_utf8_bytes_and_accepts_the_exact_ceiling() {
    for (field, max_bytes) in [
        ("specializations.entries[].platform", 64),
        ("specializations.entries[].id", 128),
        ("specializations.entries[].summary", 512),
        ("specializations.entries[].other_platform_behavior", 512),
    ] {
        let ascii = "x".repeat(max_bytes);
        let unicode = "é".repeat(max_bytes / 2);
        let just_below = format!("{}x", "é".repeat((max_bytes - 2) / 2));
        assert_eq!(just_below.len(), max_bytes - 1);
        assert_eq!(unicode.len(), max_bytes);

        for label in [&ascii, &unicode, &just_below] {
            assert!(
                validate_bounded_label(label, field, max_bytes).is_ok(),
                "{field}: {} bytes must fit",
                label.len()
            );
        }

        let just_above = format!("{unicode}x");
        assert_eq!(just_above.len(), max_bytes + 1);
        assert!(just_above.chars().count() <= max_bytes);
        assert!(
            matches!(
                validate_bounded_label(&just_above, field, max_bytes),
                Err(PreflightManifestError::InvalidField { field: actual, .. })
                    if actual == field
            ),
            "{field}: one extra UTF-8 byte must fail on the field supplied by the caller"
        );
    }
}
