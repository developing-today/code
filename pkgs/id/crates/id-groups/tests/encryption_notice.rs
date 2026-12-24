#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::encryption::notice::{NO_SCHEME, SCHEME_KEY, metadata, scheme_value, status};
use id_groups::groups::{Policy, Scheme};

#[test]
fn notice_reports_none_when_policy_has_no_scheme() {
    let policy = Policy::default();
    assert_eq!(SCHEME_KEY, "scheme");
    assert_eq!(NO_SCHEME, "none");
    assert_eq!(scheme_value(&policy), "none");
    assert_eq!(metadata(&policy), vec![("scheme", "none".to_owned())]);
    assert_eq!(status(&policy), "scheme: none");
}

#[test]
fn notice_reports_name_and_version_when_scheme_is_present() {
    let policy = Policy {
        scheme: Some(Scheme {
            name: "datascheme".to_owned(),
            version: 1,
        }),
        ..Policy::default()
    };
    assert_eq!(scheme_value(&policy), "datascheme v1");
    assert_eq!(
        metadata(&policy),
        vec![("scheme", "datascheme v1".to_owned())]
    );
    assert_eq!(status(&policy), "scheme: datascheme v1");
}
