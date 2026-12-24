#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{FilterPattern, PolicyError};

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn exact_any_version_and_family_patterns_match_accurately() {
    let exact: FilterPattern = "tint@1".parse().unwrap();
    assert!(exact.matches(&fref("tint@1")));
    assert!(!exact.matches(&fref("tint@2")));

    let any_ver: FilterPattern = "tint".parse().unwrap();
    assert!(any_ver.matches(&fref("tint@1")));
    assert!(any_ver.matches(&fref("tint@2")));
    assert!(!any_ver.matches(&fref("fx/tint@1")));

    let family: FilterPattern = "fx/*".parse().unwrap();
    assert!(family.matches(&fref("fx/sparkle@1")));
    assert!(family.matches(&fref("fx/glow@3")));
    assert!(!family.matches(&fref("fx2/glow@1")));
    assert!(!family.matches(&fref("fx@1")));

    assert_eq!(String::from(family), "fx/*");
}

#[test]
fn malformed_filter_patterns_return_invalid_filter_pattern() {
    for bad in ["", "/*", "tint@", "@1", "fx/*/*"] {
        assert_eq!(
            bad.parse::<FilterPattern>().unwrap_err(),
            PolicyError::InvalidFilterPattern(bad.to_owned())
        );
    }
}
