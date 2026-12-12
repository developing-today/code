#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{IdUriV2, IdUriV2Error};

#[test]
fn all_forbidden_capability_query_keys_are_rejected_case_insensitively() {
    for key in [
        "cap",
        "CAP",
        "Capability",
        "token",
        "TOKEN",
        "secret",
        "Secret",
        "admin_token",
        "ADMIN_TOKEN",
    ] {
        let with_val = format!("id://node.example/obj?view=1&{key}=abc");
        assert_eq!(
            IdUriV2::parse(&with_val),
            Err(IdUriV2Error::CapabilityInUri(key.to_owned())),
            "expected CapabilityInUri for {with_val}"
        );

        let bare_key = format!("id://node.example/obj?{key}");
        assert_eq!(
            IdUriV2::parse(&bare_key),
            Err(IdUriV2Error::CapabilityInUri(key.to_owned())),
            "expected CapabilityInUri for {bare_key}"
        );
    }
}
