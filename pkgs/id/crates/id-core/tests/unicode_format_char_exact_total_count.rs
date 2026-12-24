#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::is_format_char;

#[test]
fn unicode_16_cf_count_and_all_range_neighbors_are_exact() {
    const RANGES: &[(u32, u32)] = &[
        (0x00AD, 0x00AD),
        (0x0600, 0x0605),
        (0x061C, 0x061C),
        (0x06DD, 0x06DD),
        (0x070F, 0x070F),
        (0x0890, 0x0891),
        (0x08E2, 0x08E2),
        (0x180E, 0x180E),
        (0x200B, 0x200F),
        (0x202A, 0x202E),
        (0x2060, 0x2064),
        (0x2066, 0x206F),
        (0xFEFF, 0xFEFF),
        (0xFFF9, 0xFFFB),
        (0x110BD, 0x110BD),
        (0x110CD, 0x110CD),
        (0x13430, 0x1343F),
        (0x1BCA0, 0x1BCA3),
        (0x1D173, 0x1D17A),
        (0xE0001, 0xE0001),
        (0xE0020, 0xE007F),
    ];

    let mut total = 0usize;
    for cp in 0u32..=0x10_FFFF {
        if let Some(ch) = char::from_u32(cp)
            && is_format_char(ch)
        {
            total += 1;
        }
    }
    assert_eq!(total, 170);

    for &(lo, hi) in RANGES {
        let before = char::from_u32(lo - 1).unwrap();
        let after = char::from_u32(hi + 1).unwrap();
        assert!(
            !is_format_char(before),
            "U+{:04X} before range must be false",
            lo - 1
        );
        assert!(
            !is_format_char(after),
            "U+{:04X} after range must be false",
            hi + 1
        );
    }
}
