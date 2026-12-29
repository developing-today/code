#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::normalize_d1_uri;

#[test]
fn normalize_d1_uri_folds_portable_d1_uris_and_preserves_others() {
    assert_eq!(
        normalize_d1_uri("ID://ANY/GRAPH/V2/OBJ/RAW-BLAKE3-256.ABCDEF"),
        "id://any/graph/v2/obj/raw-blake3-256.abcdef"
    );
    assert_eq!(
        normalize_d1_uri("Id://Any/Graph/V2/Head/ABC"),
        "id://any/graph/v2/head/abc"
    );

    for non_d1 in [
        "",
        "HELLO WORLD",
        "ID://LOCAL/GRAPH/V2/OBJ/ABC",
        "https://EXAMPLE.COM/Path",
        "id://any/graph/v2",
    ] {
        assert_eq!(normalize_d1_uri(non_d1), non_d1);
    }
}
