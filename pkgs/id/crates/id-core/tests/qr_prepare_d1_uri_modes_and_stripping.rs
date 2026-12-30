#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::prepare_d1_uri;

#[test]
fn prepare_d1_uri_selects_alnum_or_byte_and_strips_query_and_fragment() {
    let obj = "id://any/graph/v2/obj/raw-blake3-256.abcdef0123456789";
    let (p1, alnum1) = prepare_d1_uri(&format!("{obj}?view=raw#top")).unwrap();
    assert!(alnum1);
    assert_eq!(p1, obj.to_ascii_uppercase());

    // Mixed-case prefix is accepted.
    let (p2, alnum2) = prepare_d1_uri("ID://ANY/GRAPH/V2/obj/abc#frag").unwrap();
    assert!(alnum2);
    assert_eq!(p2, "ID://ANY/GRAPH/V2/OBJ/ABC");

    // Set URI with '=' and ',' falls back to lowercase byte mode.
    let set_uri = "ID://ANY/GRAPH/V2/set/head/abc/verbs=nest,reply?limit=5";
    let (p3, alnum3) = prepare_d1_uri(set_uri).unwrap();
    assert!(!alnum3);
    assert_eq!(p3, "id://any/graph/v2/set/head/abc/verbs=nest,reply");
}

#[test]
fn prepare_d1_uri_rejects_non_portable_prefixes() {
    for bad in [
        "",
        "id://home.lan/graph/v2/obj/abc",
        "id://any/graph/v1/obj/abc",
        "https://example.com/graph/v2/obj/abc",
        "id://any/graph/v2",
    ] {
        assert!(prepare_d1_uri(bad).is_err(), "{bad:?} should be rejected");
    }
}
