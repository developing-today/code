#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Integration test for `id_core::graph::term::{ObjectRef, Term}` content
//! and envelope reference serialization round-trips.
//!
//! ABI drift audit (2026-12-26): pure Rust graph-term serialization test
//! with no FFI exports or Roc platform ABI surface (verified against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`).

use id_core::graph::term::{KIND_CONTENT, KIND_ENVELOPE, ObjectRef, Term};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn content_and_envelope_refs_roundtrip_and_stay_distinct() {
    assert_eq!(KIND_CONTENT, 1);
    assert_eq!(KIND_ENVELOPE, 2);

    let cid = ContentId::new(HashProfile::RawBlake3_256, [0x55; 32]);
    let atlas_cid = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0x55; 32]);
    let eid = EnvelopeId::from_content_id(cid);

    let content_term = Term::Object(ObjectRef::Content(cid));
    let atlas_term = Term::Object(ObjectRef::Content(atlas_cid));
    let env_term = Term::Object(ObjectRef::Envelope(eid));

    assert_eq!(content_term.object_ref(), Some(&ObjectRef::Content(cid)));
    assert_eq!(env_term.object_ref(), Some(&ObjectRef::Envelope(eid)));

    let c_bytes = content_term.to_bytes().unwrap();
    let a_bytes = atlas_term.to_bytes().unwrap();
    let e_bytes = env_term.to_bytes().unwrap();

    assert_ne!(c_bytes, e_bytes);
    assert_ne!(c_bytes, a_bytes);

    assert_eq!(Term::from_bytes(&c_bytes).unwrap(), content_term);
    assert_eq!(Term::from_bytes(&a_bytes).unwrap(), atlas_term);
    assert_eq!(Term::from_bytes(&e_bytes).unwrap(), env_term);
}
