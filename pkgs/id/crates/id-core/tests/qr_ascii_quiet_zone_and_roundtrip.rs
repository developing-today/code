#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{EcLevel, ascii, ascii_with_ec, decode_ascii, encode};

#[test]
fn ascii_dimensions_cells_and_custom_quiet_zones() {
    let m = encode("ascii-test").unwrap();
    assert_eq!(ascii("ascii-test").unwrap(), m.to_ascii());

    for qz in [0usize, 1, 4, 5] {
        let rendered = m.to_ascii_with_quiet(qz);
        assert!(!rendered.as_bytes().contains(&0x1B));
        let total = m.size + 2 * qz;
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), total);
        for line in &lines {
            assert_eq!(line.len(), total * 2);
            assert!(
                line.as_bytes()
                    .chunks_exact(2)
                    .all(|pair| pair == b"##" || pair == b"  ")
            );
        }
        assert_eq!(decode_ascii(&rendered).unwrap(), "ascii-test");
    }

    let h_out = ascii_with_ec("level-h", EcLevel::H).unwrap();
    assert_eq!(decode_ascii(&h_out).unwrap(), "level-h");
}
