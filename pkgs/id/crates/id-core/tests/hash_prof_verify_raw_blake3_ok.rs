#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::{ProfileDispatch, Verified};
use id_core::id_shape::{ContentId, HashProfile};

#[test]
fn verify_bytes_accepts_arbitrary_binary_under_raw_blake3() {
    let data = [0x00_u8, 0xff, 0x80, 0xfe, 0x42];
    let id = ContentId::of_bytes(HashProfile::RawBlake3_256, &data).unwrap();
    let verified = ProfileDispatch::default().verify_bytes(&id, &data).unwrap();
    assert_eq!(
        verified,
        Verified {
            profile: HashProfile::RawBlake3_256,
            bytes: data.len() as u64,
        }
    );
}
