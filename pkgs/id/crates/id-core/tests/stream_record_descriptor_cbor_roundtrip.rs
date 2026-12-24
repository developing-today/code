#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::stream_record::{NamespaceId, StreamDescriptor, StreamState};

#[test]
fn descriptor_canonical_cbor_roundtrips_and_enforces_final_ref_invariant() {
    let ns = NamespaceId::new([1u8; 32]);
    let desc = StreamDescriptor::open(ns, "text/plain", [2u8; 32], 42).unwrap();
    let bytes = desc.canonical_bytes().unwrap();
    assert_eq!(StreamDescriptor::decode(&bytes).unwrap(), desc);

    // Completed with final_ref round-trips cleanly.
    let mut completed = desc.clone();
    completed.state = StreamState::Completed;
    completed.final_ref = Some(ContentId::of_bytes(HashProfile::RawBlake3_256, b"final").unwrap());
    let cbytes = completed.canonical_bytes().unwrap();
    assert_eq!(StreamDescriptor::decode(&cbytes).unwrap(), completed);

    // Completed without final_ref must be rejected on decode.
    let mut bad_completed = desc.clone();
    bad_completed.state = StreamState::Completed;
    let bad_bytes = bad_completed.canonical_bytes().unwrap();
    assert!(StreamDescriptor::decode(&bad_bytes).is_err());

    // Open with final_ref must be rejected on decode.
    let mut bad_open = desc;
    bad_open.final_ref = Some(ContentId::of_bytes(HashProfile::RawBlake3_256, b"final").unwrap());
    let bad_open_bytes = bad_open.canonical_bytes().unwrap();
    assert!(StreamDescriptor::decode(&bad_open_bytes).is_err());
}
