#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn string_encoding_roundtrips_utf8_and_embedded_nul_in_order() {
    let samples = ["", "a", "a\0", "a\0b", "ab", "caf\u{00e9}", "\u{1f980}"];
    let mut keys = Vec::new();

    for s in samples {
        let key = TupleEncoder::new().string(s).build();
        assert_eq!(
            decode(&key).unwrap(),
            vec![TupleValue::String(s.to_owned())]
        );
        keys.push(key);
    }

    for pair in keys.windows(2) {
        assert!(pair[0] < pair[1], "{:?} !< {:?}", pair[0], pair[1]);
    }
}
