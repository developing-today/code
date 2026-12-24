#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{EcLevel, decode_halfblock, encode, halfblock, halfblock_with_ec};

#[test]
fn halfblock_dimensions_alphabet_and_custom_quiet_zones() {
    let m = encode("halfblock-test").unwrap();
    assert_eq!(halfblock("halfblock-test").unwrap(), m.to_halfblock());

    for qz in [0usize, 2, 4, 6] {
        let rendered = m.to_halfblock_with_quiet(qz);
        assert!(!rendered.as_bytes().contains(&0x1B));
        let total = m.size + 2 * qz;
        let expected_lines = total.div_ceil(2);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), expected_lines);
        for line in &lines {
            assert_eq!(line.chars().count(), total);
            assert!(line.chars().all(|c| matches!(c, '█' | '▀' | '▄' | ' ')));
        }
        assert_eq!(decode_halfblock(&rendered).unwrap(), "halfblock-test");
    }

    let q_out = halfblock_with_ec("level-q", EcLevel::Q).unwrap();
    assert_eq!(decode_halfblock(&q_out).unwrap(), "level-q");
}
