#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::encryption::notice` (Refs #10192).

use id_groups::encryption::notice::{NO_SCHEME, SCHEME_KEY, metadata, scheme_value, status};
use id_groups::groups::{Policy, Scheme, Template};

#[test]
fn notice_reports_none_when_policy_has_no_scheme() {
    let mut policy = Policy::from_template(Template::Small);
    policy.scheme = None;
    assert_eq!(scheme_value(&policy), NO_SCHEME);
    assert_eq!(metadata(&policy), vec![(SCHEME_KEY, NO_SCHEME.to_owned())]);
    assert_eq!(status(&policy), format!("{SCHEME_KEY}: {NO_SCHEME}"));
}

#[test]
fn notice_formats_present_scheme_in_metadata_and_status() {
    let mut policy = Policy::from_template(Template::Small);
    policy.scheme = Some(Scheme {
        name: "data-scheme".to_owned(),
        version: 1,
    });
    let val = scheme_value(&policy);
    assert!(val.contains("data-scheme"));
    let meta = metadata(&policy);
    assert_eq!(meta.len(), 1);
    assert_eq!(meta[0].0, SCHEME_KEY);
    assert_eq!(meta[0].1, val);
    assert_eq!(status(&policy), format!("{SCHEME_KEY}: {val}"));
}

#[test]
fn notice_constants_are_stable() {
    assert_eq!(SCHEME_KEY, "scheme");
    assert_eq!(NO_SCHEME, "none");
}
