//! ABI drift-audit note: pure-Rust integration test exercising
//! `pkgs/id/crates/id-core/src/graph/space_binding.rs` and
//! `pkgs/id/crates/id-core/src/test_forgeries.rs` with zero FFI exports or host shims.
//! The authoritative Roc/WASM host ABI contracts live in
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).
//!
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::VerifyingKey;
use id_core::graph::space_binding::{ED25519_PUBLIC_KEY_TAG, SpaceAddress, SpaceError};

#[path = "../src/test_forgeries.rs"]
mod test_forgeries;
use id_core::graph::term::{ObjectRef, Term};
use id_core::id_shape::{ArrayId, ContentId, HashProfile, Id};

#[test]
fn off_curve_and_short_keys_fail_as_invalid_key() {
    let off_curve = (0u8..=255)
        .map(|n| {
            let mut b = [0u8; 32];
            b[0] = n;
            b[31] = 0x7f;
            b
        })
        .find(|b| VerifyingKey::from_bytes(b).is_err())
        .expect("off-curve y coordinate exists");
    assert_eq!(
        SpaceAddress::for_key(off_curve),
        Err(SpaceError::InvalidKey)
    );

    let short_term = Term::typed(ED25519_PUBLIC_KEY_TAG, vec![1u8; 31])
        .to_bytes()
        .unwrap();
    let arr = ArrayId::new(vec![None, Some(short_term)]).unwrap();
    assert_eq!(
        SpaceAddress::from_array_id(&arr),
        Err(SpaceError::InvalidKey)
    );
}

#[test]
fn non_term_slot_object_ref_slot_and_content_id_fail_as_malformed() {
    let raw_non_term = ArrayId::new(vec![None, Some(b"not-cbor".to_vec())]).unwrap();
    assert!(matches!(
        SpaceAddress::from_array_id(&raw_non_term),
        Err(SpaceError::Malformed(_))
    ));

    let obj_term = Term::Object(ObjectRef::Content(ContentId::new(
        HashProfile::RawBlake3_256,
        [0u8; 32],
    )))
    .to_bytes()
    .unwrap();
    let arr_obj = ArrayId::new(vec![None, Some(obj_term)]).unwrap();
    assert!(matches!(
        SpaceAddress::from_array_id(&arr_obj),
        Err(SpaceError::Malformed(_))
    ));

    let content_bytes =
        Id::Content(ContentId::new(HashProfile::RawBlake3_256, [0u8; 32])).to_bytes();
    assert!(matches!(
        SpaceAddress::from_bytes(&content_bytes),
        Err(SpaceError::Malformed(_))
    ));
    assert!(matches!(
        SpaceAddress::from_bytes(&[]),
        Err(SpaceError::Malformed(_))
    ));
}

#[test]
fn weak_small_order_identity_key_fails_as_invalid_key() {
    let weak_key = test_forgeries::IDENTITY_KEY;
    assert!(
        VerifyingKey::from_bytes(&weak_key).is_ok_and(|vk| vk.is_weak()),
        "IDENTITY_KEY must be a weak Ed25519 point"
    );
    assert_eq!(SpaceAddress::for_key(weak_key), Err(SpaceError::InvalidKey));

    let weak_term = Term::typed(ED25519_PUBLIC_KEY_TAG, weak_key.to_vec())
        .to_bytes()
        .unwrap();
    let arr = ArrayId::new(vec![None, Some(weak_term)]).unwrap();
    assert_eq!(
        SpaceAddress::from_array_id(&arr),
        Err(SpaceError::InvalidKey)
    );
    let bytes = Id::Array(arr).to_bytes();
    assert_eq!(
        SpaceAddress::from_bytes(&bytes),
        Err(SpaceError::InvalidKey)
    );
}
