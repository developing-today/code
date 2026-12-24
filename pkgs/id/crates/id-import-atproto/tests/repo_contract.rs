#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::cbor::Value;
use id_import_atproto::did::AtprotoKey;
use id_import_atproto::repo::{Commit, ingest_car};

#[test]
fn commit_from_value_and_ingest_car_reject_invalid_inputs() {
    assert!(Commit::from_value(&Value::Null).is_err());
    assert!(Commit::from_value(&Value::Int(3)).is_err());
    assert!(Commit::from_value(&Value::Map(Vec::new())).is_err());

    // Valid compressed P-256 generator point encoded as did:key
    let key =
        AtprotoKey::parse_did_key("did:key:zDnaerDaTF5BXEavCrfRZEk316dpbLsfPDZ3WJ5hRTPFU2169")
            .unwrap();
    assert!(ingest_car(&[], "did:plc:example", &key, None).is_err());
    assert!(ingest_car(b"not-a-car-file", "did:plc:example", &key, None).is_err());
}
