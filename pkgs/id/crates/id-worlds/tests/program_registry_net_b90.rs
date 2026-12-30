#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, REGISTRY_ALPN, RegistryRequest, RegistryResponse,
};

#[test]
fn registry_net_constants_match_protocol_contract() {
    assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
    assert_eq!(MAX_LIST_RECORDS, 100_000);
    assert!(MAX_BUNDLE_FILE_BYTES > 0);
}

#[test]
fn registry_request_variants_roundtrip_json() {
    let cases = [
        RegistryRequest::List {
            author: Some("aabbcc".to_owned()),
            name: None,
        },
        RegistryRequest::Fetch {
            content_hash: "deadbeef".to_owned(),
        },
        RegistryRequest::Publish { length: 4096 },
        RegistryRequest::Unpublish {
            content_hash: "deadbeef".to_owned(),
            signature: "010203".to_owned(),
        },
    ];

    for req in cases {
        let json = serde_json::to_string(&req).unwrap();
        let back: RegistryRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back, req);
    }
}

#[test]
fn registry_response_roundtrip_and_unknown_field_rejection() {
    let cases = [
        RegistryResponse::Records { count: 12 },
        RegistryResponse::Bundle { length: 2048 },
        RegistryResponse::Error {
            code: "not_found".to_owned(),
            message: "bundle not listed".to_owned(),
        },
    ];

    for resp in cases {
        let json = serde_json::to_string(&resp).unwrap();
        let back: RegistryResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back, resp);
    }

    let bad_req = r#"{"op":"fetch","content_hash":"abc","extra":true}"#;
    assert!(serde_json::from_str::<RegistryRequest>(bad_req).is_err());

    let bad_resp = r#"{"status":"records","count":1,"extra":true}"#;
    assert!(serde_json::from_str::<RegistryResponse>(bad_resp).is_err());
}
