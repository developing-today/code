#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{CodecProfile, PROFILE_V1, TypeId, TypeName, TypedValue, ValueError};

#[test]
fn decode_strict_enforces_profile_boundary_and_critical_types() {
    let profile = CodecProfile::new(&["ext/must-understand/v1"]);

    let critical_val = TypedValue::opaque(
        TypeId::registered("ext/must-understand/v1"),
        vec![1, 2],
    );
    assert_eq!(
        TypedValue::decode_strict(&profile, &critical_val.encode()).unwrap_err(),
        ValueError::UnknownCriticalType {
            type_id: "ext/must-understand/v1".to_owned(),
        }
    );

    let non_critical = TypedValue::opaque(TypeId::registered("ext/optional/v1"), vec![3, 4]);
    assert_eq!(
        TypedValue::decode_strict(&profile, &non_critical.encode()).unwrap(),
        non_critical
    );

    let wrong_profile = TypedValue::opaque(
        TypeId {
            profile: "other-codec/v2".to_owned(),
            name: TypeName::Code(7),
        },
        vec![],
    );
    assert_eq!(
        TypedValue::decode_strict(&profile, &wrong_profile.encode()).unwrap_err(),
        ValueError::ProfileMismatch {
            expected: PROFILE_V1.to_owned(),
            found: "other-codec/v2".to_owned(),
        }
    );
}
