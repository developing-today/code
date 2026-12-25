#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{
    D1_MAX_VERSION, EcLevel, d1_ascii, d1_halfblock, d1_svg, decode_ascii, decode_halfblock,
    decode_svg, encode_d1_uri, normalize_d1_uri,
};

#[test]
fn d1_uri_encoders_roundtrip_and_strip_query_fragment() {
    let uri = "id://any/graph/v2/obj/raw-blake3-256.00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    let m = encode_d1_uri(uri).unwrap();
    assert!(m.version <= D1_MAX_VERSION);
    assert_eq!(m.ec, EcLevel::M);
    assert_eq!(encode_d1_uri(&format!("{uri}?a=1#b")).unwrap(), m);

    assert_eq!(
        normalize_d1_uri(&decode_svg(&d1_svg(uri).unwrap()).unwrap()),
        uri
    );
    assert_eq!(
        normalize_d1_uri(&decode_halfblock(&d1_halfblock(uri).unwrap()).unwrap()),
        uri
    );
    assert_eq!(
        normalize_d1_uri(&decode_ascii(&d1_ascii(uri).unwrap()).unwrap()),
        uri
    );
}

#[test]
fn d1_uri_exceeding_v10_m_capacity_is_rejected() {
    let too_long_alnum = format!("id://any/graph/v2/obj/{}", "a".repeat(350));
    assert!(encode_d1_uri(&too_long_alnum).is_err());

    let too_long_byte = format!("id://any/graph/v2/set/verbs={}", "a,".repeat(120));
    assert!(encode_d1_uri(&too_long_byte).is_err());
}
