#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};

#[test]
fn verify_bytes_rejects_content_exceeding_max_content_bytes() {
    let payload = [0xaa_u8; 32];
    let id = ContentId::of_bytes(HashProfile::RawBlake3_256, &payload).unwrap();

    let exact = ProfileDispatch::new(ParsePolicy::ALL, 32);
    assert!(exact.verify_bytes(&id, &payload).is_ok());

    let tight = ProfileDispatch::new(ParsePolicy::ALL, 31);
    let err = tight.verify_bytes(&id, &payload).unwrap_err();
    assert!(matches!(
        err.rejection(),
        Some(IdShapeError::ResourceLimit { actual: 32, .. })
    ));
}
