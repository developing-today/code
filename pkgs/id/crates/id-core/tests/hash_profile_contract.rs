#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::hash_profile::{
    COMPILED_VERIFIERS, DEFAULT_MAX_CONTENT_BYTES, ProfileDispatch,
};
use id_core::id_shape::ParsePolicy;

#[test]
fn compiled_verifiers_and_profile_dispatch_resolution() {
    assert_eq!(DEFAULT_MAX_CONTENT_BYTES, 64 << 30);
    assert_eq!(COMPILED_VERIFIERS.len(), 2);

    let dispatch = ProfileDispatch::default();
    assert_eq!(dispatch.policy(), ParsePolicy::ALL);

    for verifier in &COMPILED_VERIFIERS {
        let resolved = dispatch
            .resolve(verifier.profile())
            .expect("resolve compiled profile");
        assert_eq!(resolved.token(), verifier.token());

        let by_token = dispatch
            .resolve_token(verifier.token())
            .expect("resolve by exact token");
        assert_eq!(by_token.profile(), verifier.profile());

        let mut st_a = verifier.start();
        st_a.update(b"hello ").expect("update a1");
        st_a.update(b"world").expect("update a2");
        let digest_a = st_a.finish().expect("finish a");

        let mut st_b = verifier.start();
        st_b.update(b"hello world").expect("update b");
        let digest_b = st_b.finish().expect("finish b");

        assert_eq!(digest_a, digest_b);
    }

    assert!(dispatch.resolve_token("unknown-hash-profile").is_err());
}
