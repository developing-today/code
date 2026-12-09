#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::blob::BlobError;
use fleet_kv::blob_read::ValueError;
use fleet_kv::central::CentralError;

#[test]
fn value_error_conversions_from_blob_and_central() {
    let from_blob: ValueError = BlobError::MalformedRef("bad ref").into();
    assert!(matches!(from_blob, ValueError::Blob(_)));

    let from_central: ValueError = CentralError::Malformed("bad row").into();
    assert!(matches!(from_central, ValueError::Central(_)));
}
