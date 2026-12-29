//! Integration contract tests for `id_worlds::program_registry_net` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::program_registry_net::{
    MAX_LIST_RECORDS, REGISTRY_ALPN, RegistryNetError, RegistryRequest, RegistryResponse,
};

#[test]
fn registry_wire_constants_and_serde_roundtrips() {
    assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
    assert_eq!(MAX_LIST_RECORDS, 100_000);

    let requests = [
        RegistryRequest::List {
            author: Some(String::from("abcd")),
            name: None,
        },
        RegistryRequest::Fetch {
            content_hash: String::from("0123456789abcdef"),
        },
        RegistryRequest::Publish { length: 4096 },
        RegistryRequest::Unpublish {
            content_hash: String::from("0123456789abcdef"),
            signature: String::from("sig-hex"),
        },
    ];
    for req in requests {
        let json = serde_json::to_string(&req).unwrap();
        let back: RegistryRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back, req);
    }

    // Unknown fields must be rejected by deny_unknown_fields.
    let extra = r#"{"op":"fetch","content_hash":"abc","unexpected":true}"#;
    assert!(serde_json::from_str::<RegistryRequest>(extra).is_err());

    let responses = [
        RegistryResponse::Records { count: 3 },
        RegistryResponse::Bundle { length: 1024 },
        RegistryResponse::Error {
            code: String::from("not_found"),
            message: String::from("missing bundle"),
        },
    ];
    for resp in responses {
        let json = serde_json::to_string(&resp).unwrap();
        let back: RegistryResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back, resp);
    }

    let err = RegistryNetError::Invalid(String::from("bad digest"));
    assert!(err.to_string().contains("bad digest"));
}
