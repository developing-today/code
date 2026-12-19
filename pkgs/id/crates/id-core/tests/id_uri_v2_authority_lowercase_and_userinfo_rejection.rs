#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{IdUriV2, IdUriV2Error};

#[test]
fn authority_is_lowercased_while_path_segments_preserve_case() {
    let parsed = IdUriV2::parse("id://NODE.Example.COM/Objects/AbC").unwrap();
    assert_eq!(parsed.authority, "node.example.com");
    assert_eq!(parsed.segments, vec!["Objects", "AbC"]);
    assert_eq!(parsed.to_string(), "id://node.example.com/Objects/AbC");
}

#[test]
fn empty_authority_and_userinfo_at_sign_are_rejected() {
    for bad in [
        "id://",
        "id:///objects/abc",
        "id://?view=raw",
        "id://#frag",
        "id://user@node.example/objects/abc",
        "id://user:pass@node.example/objects/abc",
    ] {
        assert_eq!(
            IdUriV2::parse(bad),
            Err(IdUriV2Error::InvalidAuthority),
            "expected InvalidAuthority for {bad:?}"
        );
    }
}
