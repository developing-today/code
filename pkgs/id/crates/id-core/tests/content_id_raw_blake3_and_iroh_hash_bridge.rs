#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::content_id::{
    IROH_BASE32_LEN, IROH_HEX_LEN, IROH_PROFILE, from_iroh_hash, raw_content_id, to_iroh_hash,
};
use id_core::id_shape::HashProfile;

#[test]
fn constants_and_raw_content_id_match_blake3_and_iroh_hash() {
    assert_eq!(IROH_PROFILE, HashProfile::RawBlake3_256);
    assert_eq!(IROH_HEX_LEN, 64);
    assert_eq!(IROH_BASE32_LEN, 52);

    for payload in [b"".as_slice(), b"hello", b"\x00\xff\x10binary"] {
        let id = raw_content_id(payload);
        assert_eq!(id.profile(), HashProfile::RawBlake3_256);
        assert_eq!(id.digest(), blake3::hash(payload).as_bytes());

        let iroh_hash = to_iroh_hash(&id).unwrap();
        assert_eq!(iroh_hash.as_bytes(), id.digest());
        assert_eq!(from_iroh_hash(&iroh_hash), id);
        assert!(id.verify(payload).is_ok());
    }
}
