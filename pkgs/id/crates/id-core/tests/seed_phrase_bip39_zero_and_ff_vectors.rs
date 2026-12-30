//! Integration oracle verifying official BIP39 32-byte all-zero and all-0xff
//! English vectors encode and decode verbatim.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode, encode};

#[test]
fn official_zero_and_ff_vectors_round_trip() {
    let zero = [0_u8; 32];
    let zero_phrase = encode(&zero).expect("encode zero");
    let expected_zero = std::iter::repeat_n("abandon", 23)
        .chain(["art"])
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(zero_phrase, expected_zero);
    assert_eq!(&decode(&zero_phrase).expect("decode zero")[..], &zero[..]);

    let ff = [0xff_u8; 32];
    let ff_phrase = encode(&ff).expect("encode ff");
    let expected_ff = std::iter::repeat_n("zoo", 23)
        .chain(["vote"])
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(ff_phrase, expected_ff);
    assert_eq!(&decode(&ff_phrase).expect("decode ff")[..], &ff[..]);
}
