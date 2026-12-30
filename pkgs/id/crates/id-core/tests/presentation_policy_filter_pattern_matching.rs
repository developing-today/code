#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{FilterPattern, PolicyError};

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn filter_pattern_matches_exact_any_version_and_family_boundaries() {
    let exact: FilterPattern = "tint@1".parse().unwrap();
    assert!(exact.matches(&fref("tint@1")));
    assert!(!exact.matches(&fref("tint@2")));
    assert_eq!(String::from(exact), "tint@1");

    let any: FilterPattern = "blur".parse().unwrap();
    assert!(any.matches(&fref("blur@1")));
    assert!(any.matches(&fref("blur@9")));
    assert!(!any.matches(&fref("blur/soft@1")));
    assert_eq!(String::from(any), "blur");

    let fam: FilterPattern = "fx/*".parse().unwrap();
    assert!(fam.matches(&fref("fx/sparkle@1")));
    assert!(fam.matches(&fref("fx/glow/soft@2")));
    assert!(!fam.matches(&fref("fx@1")));
    assert!(!fam.matches(&fref("fxx/sparkle@1")));
    assert_eq!(String::from(fam), "fx/*");

    for bad in ["", "/*", "Tint@1", "tint@0", "fx/*@1"] {
        assert_eq!(
            bad.parse::<FilterPattern>(),
            Err(PolicyError::InvalidFilterPattern(bad.to_owned()))
        );
    }
}
