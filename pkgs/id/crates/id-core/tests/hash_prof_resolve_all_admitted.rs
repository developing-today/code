#![allow(clippy::unwrap_used, clippy::expect_used)]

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
