#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::id_uri_parse::{
    CONTENT_PROFILE, IdUriV1, MAX_ALIAS_LEN, SCHEME, UriTarget, VERSION, parse,
};

#[test]
fn v1_constants_and_array_uris_roundtrip() {
    assert_eq!(SCHEME, "id");
    assert_eq!(VERSION, "v1");
    assert_eq!(CONTENT_PROFILE, "raw-blake3-256");
    assert_eq!(MAX_ALIAS_LEN, 63);

    let empty = parse("id://local/ns/v1/array").unwrap();
    assert_eq!(empty.resolver_hint(), "local");
    assert_eq!(empty.namespace(), "ns");
    assert_eq!(empty.target(), &UriTarget::Array(ArrayAddress::empty()));
    assert_eq!(empty.format(), "id://local/ns/v1/array");

    let complex = IdUriV1::parse("id://r1/my%2Fns/v1/array/~/b./b.a%2Fb%20c").unwrap();
    assert_eq!(complex.namespace(), "my/ns");
    assert_eq!(
        complex.target(),
        &UriTarget::Array(ArrayAddress::new(vec![
            None,
            Some(Vec::new()),
            Some(b"a/b c".to_vec()),
        ]))
    );
    assert_eq!(
        complex.to_string(),
        "id://r1/my%2Fns/v1/array/~/b./b.a%2Fb%20c"
    );
}
