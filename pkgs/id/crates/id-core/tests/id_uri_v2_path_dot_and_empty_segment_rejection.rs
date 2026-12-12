#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{IdUriV2, IdUriV2Error};

#[test]
fn empty_and_dot_segments_including_percent_encoded_are_rejected() {
    for bad in [
        "id://node.example/",
        "id://node.example/a/",
        "id://node.example/a//b",
        "id://node.example/.",
        "id://node.example/..",
        "id://node.example/a/./b",
        "id://node.example/a/../b",
        "id://node.example/%2e/b",
        "id://node.example/%2E/b",
        "id://node.example/%2e%2e/b",
        "id://node.example/%2E%2E/b",
    ] {
        assert_eq!(
            IdUriV2::parse(bad),
            Err(IdUriV2Error::InvalidPathSegment),
            "expected InvalidPathSegment for {bad:?}"
        );
    }
}
