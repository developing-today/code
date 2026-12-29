#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::setup_statement::{RecoverySet, SetupError, SetupStatement};

fn t(s: &str) -> Value {
    Value::Text(s.to_owned())
}

#[test]
fn strict_cbor_decoders_fail_closed_on_malformed_inputs() {
    let not_a_map = encode_canonical(&Value::UInt(1)).unwrap();
    assert_eq!(
        RecoverySet::from_canonical_bytes(&not_a_map),
        Err(SetupError::NotAMap)
    );
    assert_eq!(
        SetupStatement::from_canonical_bytes(&not_a_map),
        Err(SetupError::NotAMap)
    );

    let unknown_field = encode_canonical(&Value::Map(vec![(t("extra"), Value::UInt(1))])).unwrap();
    assert_eq!(
        RecoverySet::from_canonical_bytes(&unknown_field),
        Err(SetupError::UnknownField(String::from("extra")))
    );
    assert_eq!(
        SetupStatement::from_canonical_bytes(&unknown_field),
        Err(SetupError::UnknownField(String::from("extra")))
    );

    let bad_ver = encode_canonical(&Value::Map(vec![(t("version"), Value::UInt(2))])).unwrap();
    assert_eq!(
        RecoverySet::from_canonical_bytes(&bad_ver),
        Err(SetupError::UnsupportedVersion(2))
    );
    assert_eq!(
        SetupStatement::from_canonical_bytes(&bad_ver),
        Err(SetupError::UnsupportedVersion(2))
    );

    let zero_gen = encode_canonical(&Value::Map(vec![
        (t("version"), Value::UInt(1)),
        (t("set_generation"), Value::UInt(0)),
    ]))
    .unwrap();
    assert_eq!(
        RecoverySet::from_canonical_bytes(&zero_gen),
        Err(SetupError::ZeroGeneration)
    );

    let bad_ceremony = encode_canonical(&Value::Map(vec![
        (t("version"), Value::UInt(1)),
        (t("ceremony"), t("other-ceremony")),
    ]))
    .unwrap();
    assert_eq!(
        SetupStatement::from_canonical_bytes(&bad_ceremony),
        Err(SetupError::UnknownCeremony(String::from("other-ceremony")))
    );
}
