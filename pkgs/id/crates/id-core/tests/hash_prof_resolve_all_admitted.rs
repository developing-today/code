#![allow(clippy::unwrap_used, clippy::expect_used)]
// ABI.md drift audit (Run 83): pure Rust integration test for ProfileDispatch
// over HashProfile::ALL; exposes no FFI/ABI symbols or host shims and
// introduces no drift against pkgs/id/examples/roc-world/ABI.md,
// pkgs/id/examples/roc-web-wasm/ABI.md, or pkgs/id/examples/roc-stdio/platform.roc.

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{HashProfile, ParsePolicy};

#[test]
fn default_profile_dispatch_resolves_both_profiles() {
    let dispatch = ProfileDispatch::default();
    assert_eq!(dispatch.policy(), ParsePolicy::ALL);
    for profile in HashProfile::ALL {
        let verifier = dispatch.resolve(profile).unwrap();
        assert_eq!(verifier.profile(), profile);
    }
}
