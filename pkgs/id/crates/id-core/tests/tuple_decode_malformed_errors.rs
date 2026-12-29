#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::decode;

#[test]
fn decode_rejects_unknown_tags_truncation_and_invalid_utf8() {
    let malformed: [&[u8]; 7] = [
        &[0xFE],                   // unknown type tag
        &[0x15],                   // 1-byte pos int missing payload
        &[0x21, 0x00, 0x01],       // truncated float64
        &[0x01, b'a', b'b'],       // unterminated bytes
        &[0x02, b'a', 0x00],       // half-terminated string
        &[0x05, 0x14],             // unterminated nested tuple
        &[0x02, 0xFF, 0x00, 0x00], // invalid UTF-8 string
    ];

    for raw in malformed {
        assert!(decode(raw).is_err(), "{raw:?} should fail to decode");
    }
}
