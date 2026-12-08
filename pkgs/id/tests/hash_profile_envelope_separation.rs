//! Hash-profile domain separation oracles for `PayloadId` and `Envelope::id`
//! (`RawBlake3_256` vs `AtlasChunkSha256Utf8`; issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

#[test]
fn identical_payload_bytes_produce_distinct_ids_under_distinct_hash_profiles() {
    let payload = b"canonical utf-8 chunk text";
    let p_raw = PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap();
    let p_atlas = PayloadId::of(HashProfile::AtlasChunkSha256Utf8, payload).unwrap();
    assert_ne!(p_raw, p_atlas);

    let key = SigningKey::from_bytes(&[11; 32]);
    let mk = |pid: PayloadId| {
        let body = Body {
            domain: "id/profile/test".to_string(),
            context: "tenant-a".to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: pid,
            payload_length: payload.len() as u64,
        };
        Envelope::sign(body, payload.to_vec(), &key).unwrap()
    };

    let dispatch = ProfileDispatch::default();
    let e_raw = mk(p_raw);
    let e_atlas = mk(p_atlas);
    e_raw.verify(&dispatch).unwrap();
    e_atlas.verify(&dispatch).unwrap();

    assert_ne!(
        e_raw.id(HashProfile::RawBlake3_256).unwrap(),
        e_atlas.id(HashProfile::RawBlake3_256).unwrap()
    );
    // The Atlas profile is defined over UTF-8 text only, so it
    // cannot id an envelope (whose canonical bytes are binary):
    // production refuses with `invalid_profile_parameters` rather
    // than aliasing the raw-profile id — the separation holds by
    // refusal, not by a second digest.
    assert_eq!(
        e_raw
            .id(HashProfile::AtlasChunkSha256Utf8)
            .unwrap_err()
            .class(),
        "invalid_profile_parameters"
    );
}
