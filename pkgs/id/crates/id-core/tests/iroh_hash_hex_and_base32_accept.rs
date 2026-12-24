#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::iroh_hash::{BASE32_LEN, HEX_LEN, parse_hash};
use iroh_blobs::Hash;

#[test]
fn parse_hash_accepts_canonical_hex_and_base32_encodings() {
    assert_eq!(HEX_LEN, 64);
    assert_eq!(BASE32_LEN, 52);

    let expected = Hash::new(b"abc");
    let hex = expected.to_string();
    assert_eq!(hex.len(), HEX_LEN);
    assert_eq!(parse_hash(&hex).unwrap(), expected);

    let b32_upper = "MQ33HLBYIZITH75WHN2SOOUNWVEMKWCGLV45WA75GWOGZVN5TWCQ";
    assert_eq!(b32_upper.len(), BASE32_LEN);
    assert_eq!(parse_hash(b32_upper).unwrap(), expected);
    assert_eq!(
        parse_hash(&b32_upper.to_ascii_lowercase()).unwrap(),
        expected
    );
}
