#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use id_core::id_namespace::{
    CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespacePath, NamespaceRegistry,
    NamespaceRules, ResolveError, ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn b64_decodes_multiple_segments_and_reports_failing_index() {
    let mut reg = NamespaceRegistry::new(ServerAuthority::parse("h").unwrap());
    reg.declare(
        NamespaceDeclaration::new(
            "blobs",
            CoreType::Hash,
            HandlerId("blobs".to_owned()),
            Encoding::B64,
            NamespaceRules {
                case_sensitive_paths: false,
                ..NamespaceRules::default()
            },
        )
        .unwrap(),
    )
    .unwrap();

    let seg0 = [0x01u8, 0x02, 0xFF, 0xFE];
    let seg1 = b"AbCdEf";
    let url = format!(
        "id://h/blobs/{}/{}",
        URL_SAFE_NO_PAD.encode(seg0),
        URL_SAFE_NO_PAD.encode(seg1)
    );
    let sel = reg.select(&IdUri::parse(&url).unwrap()).unwrap();
    assert_eq!(
        sel.path,
        NamespacePath::Bytes(vec![seg0.to_vec(), seg1.to_vec()])
    );

    let bad_url = format!("id://h/blobs/{}/not*b64", URL_SAFE_NO_PAD.encode(seg0));
    assert_eq!(
        reg.select(&IdUri::parse(&bad_url).unwrap()),
        Err(ResolveError::BadSegment {
            index: 1,
            encoding: Encoding::B64,
        })
    );
}
