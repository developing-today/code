#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn bytes_with_embedded_nuls_roundtrip_and_sort_lexicographically() {
    let samples: [&[u8]; 5] = [
        b"",
        b"\x00",
        b"\x00\x00",
        b"\x00\xff\x00",
        b"\x01\x00\x02",
    ];

    let mut keys = Vec::new();
    for s in samples {
        let key = TupleEncoder::new().bytes(s).build();
        assert!(key.ends_with(&[0x00, 0x00]));
        assert_eq!(decode(&key).unwrap(), vec![TupleValue::Bytes(s.to_vec())]);
        keys.push(key);
    }

    for pair in keys.windows(2) {
        assert!(pair[0] < pair[1], "{:?} !< {:?}", pair[0], pair[1]);
    }
}
