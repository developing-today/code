#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{decode_matrix, encode};

#[test]
fn decode_matrix_rejects_invalid_dimensions_and_lengths() {
    assert!(decode_matrix(&[], 0).is_err());
    assert!(decode_matrix(&vec![false; 20 * 20], 20).is_err());
    for bad_size in [22usize, 23, 24, 181] {
        assert!(decode_matrix(&vec![false; bad_size * bad_size], bad_size).is_err());
    }
    // Valid size 21, wrong buffer length.
    assert!(decode_matrix(&vec![false; 21 * 21 - 1], 21).is_err());
    // All-light 21x21 fails format / Reed-Solomon verification.
    assert!(decode_matrix(&vec![false; 21 * 21], 21).is_err());
}

#[test]
fn decode_matrix_detects_single_module_bit_flip() {
    let mut m = encode("reed-solomon-guard").unwrap();
    let idx = m.modules.len() - 1;
    m.modules[idx] = !m.modules[idx];
    assert!(decode_matrix(&m.modules, m.size).is_err());
}
