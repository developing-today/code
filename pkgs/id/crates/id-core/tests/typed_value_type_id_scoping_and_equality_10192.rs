#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{PROFILE_V1, TYPE_INTEGER, TypeId, TypeName, TypedValue};

#[test]
fn foreign_profile_same_type_name_is_not_builtin_and_skips_v1_shape_check() {
    let v1_int = TypeId::registered(TYPE_INTEGER);
    assert!(v1_int.is_builtin());
    assert_eq!(v1_int.name_string(), TYPE_INTEGER);

    let code_tag = TypeId::code(42);
    assert!(!code_tag.is_builtin());
    assert_eq!(code_tag.name_string(), "code(42)");

    let foreign = TypeId {
        profile: "custom-profile/v9".to_owned(),
        name: TypeName::Registered(TYPE_INTEGER.to_owned()),
    };
    assert!(!foreign.is_builtin());
    assert_ne!(foreign, v1_int);

    // Non-8-byte payload is accepted as opaque because profile != PROFILE_V1.
    let val = TypedValue::opaque(foreign, vec![1, 2, 3]);
    let wire = val.encode();
    let decoded = TypedValue::decode(&wire).unwrap();
    assert_eq!(decoded, val);
    assert_ne!(decoded.type_id().profile, PROFILE_V1);
}
