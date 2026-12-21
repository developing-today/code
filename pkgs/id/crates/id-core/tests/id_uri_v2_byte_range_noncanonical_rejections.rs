#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{IdUriV2, IdUriV2Error};

#[test]
fn malformed_and_noncanonical_byte_ranges_are_rejected() {
    for bad in [
        "id://node.example/obj/bytes",
        "id://node.example/obj/bytes/0-9/extra",
        "id://node.example/obj/bytes/09",
        "id://node.example/obj/bytes/00-9",
        "id://node.example/obj/bytes/05-9",
        "id://node.example/obj/bytes/5-09",
        "id://node.example/obj/bytes/10-5",
        "id://node.example/obj/bytes/-5",
        "id://node.example/obj/bytes/5-",
        "id://node.example/obj/bytes/+0-5",
        "id://node.example/obj/bytes/0-99999999999999999999999",
    ] {
        assert!(
            matches!(
                IdUriV2::parse(bad),
                Err(IdUriV2Error::NoncanonicalByteRange(_))
            ),
            "expected NoncanonicalByteRange for {bad:?}"
        );
    }
}
