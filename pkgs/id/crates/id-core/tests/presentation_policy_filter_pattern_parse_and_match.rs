#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{FilterPattern, PolicyError};

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn filter_pattern_variants_parse_format_and_match() {
    let exact: FilterPattern = "tint@1".parse().unwrap();
    assert!(matches!(exact, FilterPattern::Exact(_)));
    assert_eq!(String::from(exact.clone()), "tint@1");
    assert!(exact.matches(&fref("tint@1")));
    assert!(!exact.matches(&fref("tint@2")));
    assert!(!exact.matches(&fref("fx/tint@1")));

    let any_ver: FilterPattern = "blur".parse().unwrap();
    assert!(matches!(any_ver, FilterPattern::AnyVersion(_)));
    assert_eq!(String::from(any_ver.clone()), "blur");
    assert!(any_ver.matches(&fref("blur@1")));
    assert!(any_ver.matches(&fref("blur@42")));
    assert!(!any_ver.matches(&fref("blur/soft@1")));

    let fam: FilterPattern = "fx/*".parse().unwrap();
    assert!(matches!(fam, FilterPattern::Family(_)));
    assert_eq!(String::from(fam.clone()), "fx/*");
    assert!(fam.matches(&fref("fx/sparkle@1")));
    assert!(fam.matches(&fref("fx/glow/soft@3")));
    assert!(!fam.matches(&fref("fx@1")));
    assert!(!fam.matches(&fref("fxx/sparkle@1")));
}

#[test]
fn malformed_filter_patterns_are_rejected() {
    for bad in [
        "", "/*", "@1", "tint@0", "Tint@1", "fx/*@1", "fx//glow", "tint@abc",
    ] {
        let err = bad.parse::<FilterPattern>().unwrap_err();
        assert_eq!(err, PolicyError::InvalidFilterPattern(bad.to_owned()));
        assert!(FilterPattern::try_from(bad.to_owned()).is_err());
    }
}
