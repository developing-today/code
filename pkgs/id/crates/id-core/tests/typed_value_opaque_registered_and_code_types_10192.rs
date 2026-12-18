#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{CodecProfile, TypeId, TypedValue};

#[test]
fn unknown_non_critical_registered_and_code_types_roundtrip_opaque() {
    let reg = TypedValue::opaque(
        TypeId::registered("ext/custom/v1"),
        vec![0xde, 0xad, 0xbe, 0xef],
    );
    let code = TypedValue::opaque(TypeId::code(9001), vec![1, 2, 3, 4, 5]);
    let tuple = TypedValue::tuple(vec![reg.clone(), code.clone()]);

    let profile = CodecProfile::permissive();
    for val in [reg, code, tuple] {
        let bytes = val.encode();
        let decoded = TypedValue::decode_strict(&profile, &bytes).unwrap();
        assert_eq!(decoded, val);
        assert_eq!(decoded.encode(), bytes);
    }
}
