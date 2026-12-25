#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::id_shape::{ContentId, HashProfile, IdShape};
use id_core::namespace_definition::{
    CoreAddress, CoreKind, NamespaceDefinition, NamespaceError, NamespaceId, Token,
};

fn def_for(core: CoreKind) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new("docs").unwrap(),
        core,
        handler: Token::new("handler", "core.v1").unwrap(),
        encoding_profile: Token::new("encoding", "cbor-v1").unwrap(),
        read_policy: Token::new("read", "public").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

#[test]
fn exactly_two_cores_and_derived_shape_is_rejected() {
    assert_eq!(CoreKind::ALL, [CoreKind::Content, CoreKind::Array]);
    assert_eq!(CoreKind::from_token("content").unwrap(), CoreKind::Content);
    assert_eq!(CoreKind::from_token("array").unwrap(), CoreKind::Array);
    assert_eq!(CoreKind::Content.shape(), IdShape::Content);
    assert_eq!(CoreKind::Array.shape(), IdShape::Array);
    assert_eq!(CoreKind::Content.to_string(), "content");
    assert_eq!(CoreKind::Array.to_string(), "array");

    assert_eq!(
        CoreKind::from_shape(IdShape::Content).unwrap(),
        CoreKind::Content
    );
    assert_eq!(
        CoreKind::from_shape(IdShape::Array).unwrap(),
        CoreKind::Array
    );
    let err = CoreKind::from_shape(IdShape::Derived).unwrap_err();
    assert_eq!(err.class(), "unknown_core");
    assert_eq!(
        CoreKind::from_token("derived").unwrap_err(),
        NamespaceError::UnknownCore {
            core: "derived".to_owned()
        }
    );
}

#[test]
fn admit_accepts_matching_core_and_rejects_opposite_core() {
    let content_addr = CoreAddress::Content(ContentId::new(HashProfile::RawBlake3_256, [1; 32]));
    let array_addr = CoreAddress::Array(ArrayAddress::new(vec![Some(b"slot".to_vec())]));
    assert_eq!(content_addr.core(), CoreKind::Content);
    assert_eq!(array_addr.core(), CoreKind::Array);

    let content_ns = def_for(CoreKind::Content);
    assert_eq!(
        content_ns.admit(content_addr.clone()).unwrap(),
        content_addr
    );
    assert_eq!(
        content_ns.admit(array_addr.clone()).unwrap_err(),
        NamespaceError::CoreMismatch {
            expected: CoreKind::Content,
            found: CoreKind::Array,
        }
    );

    let array_ns = def_for(CoreKind::Array);
    assert_eq!(array_ns.admit(array_addr.clone()).unwrap(), array_addr);
    assert_eq!(
        array_ns.admit(content_addr).unwrap_err(),
        NamespaceError::CoreMismatch {
            expected: CoreKind::Array,
            found: CoreKind::Content,
        }
    );
}
