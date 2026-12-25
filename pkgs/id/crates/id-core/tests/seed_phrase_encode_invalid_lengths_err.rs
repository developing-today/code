//! Integration oracle verifying that `seed_phrase::encode` rejects entropy
//! slices whose length is not in `[16, 20, 24, 28, 32]`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::encode;

#[test]
fn encode_rejects_unsupported_entropy_lengths() {
    for bad_len in [0_usize, 1, 15, 17, 31, 33, 64] {
        let buf = vec![0x5a_u8; bad_len];
        assert!(encode(&buf).is_err(), "length {bad_len} must fail");
    }
}
