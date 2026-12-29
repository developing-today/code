#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::is_format_char;

#[test]
fn script_annotation_musical_and_tag_cf_ranges_all_match() {
    let ranges: &[(u32, u32)] = &[
        (0x0600, 0x0605),
        (0x06DD, 0x06DD),
        (0x070F, 0x070F),
        (0x0890, 0x0891),
        (0x08E2, 0x08E2),
        (0x180E, 0x180E),
        (0xFFF9, 0xFFFB),
        (0x110BD, 0x110BD),
        (0x110CD, 0x110CD),
        (0x13430, 0x1343F),
        (0x1BCA0, 0x1BCA3),
        (0x1D173, 0x1D17A),
        (0xE0001, 0xE0001),
        (0xE0020, 0xE007F),
    ];
    for &(lo, hi) in ranges {
        for cp in lo..=hi {
            let ch = char::from_u32(cp).unwrap();
            assert!(is_format_char(ch), "U+{cp:04X} should be Cf");
        }
    }
}
