//! Differential check against legacy `crates/fleet/src/derived_version.rs`
//! (included by path without editing `derived_version.rs` or `build.rs`).
//!
//! Compares `Tag` and `Main` branch classes (where the grammar is identical).
//! Feature branches deliberately diverge per spec §7.3 vs legacy #8566.

#[allow(dead_code)]
#[path = "../../fleet/src/derived_version.rs"]
mod legacy;

use fleet_release::prerelease::{DeriveBranch, derive_version};
use fleet_release::version::Core;
use proptest::prelude::*;

proptest! {
    #[test]
    fn differential_derive_matches_legacy_for_tag_and_main(
        last in prop::option::of((0u64..20, 0u64..20)),
        distance in 0u64..50,
        hash in "[0-9a-f]{7}",
        on_tag in any::<bool>(),
    ) {
        let legacy_tag = last.map(|(minor, patch)| legacy::ReleaseVersion {
            major: 0,
            minor,
            patch,
        });
        let new_tag = last.map(|(minor, patch)| Core::new(minor, patch));
        let (legacy_branch, new_branch) = if on_tag && distance == 0 && last.is_some() {
            (legacy::BranchClass::Tag, DeriveBranch::Tag)
        } else {
            (legacy::BranchClass::Main, DeriveBranch::Main)
        };
        let legacy_out = legacy::derive(legacy_tag, distance, Some(&hash), &legacy_branch);
        let new_out = derive_version(new_tag, distance, Some(&hash), &new_branch, false);
        prop_assert_eq!(new_out, legacy_out, "differential derive mismatch");
    }
}

#[test]
fn differential_no_tag_no_hash_fallback() {
    let legacy_out = legacy::derive(None, 0, None, &legacy::BranchClass::Main);
    let new_out = derive_version(None, 0, None, &DeriveBranch::Main, false);
    assert_eq!(new_out, legacy_out);
    assert_eq!(new_out, "0.1.0-dev");
}
