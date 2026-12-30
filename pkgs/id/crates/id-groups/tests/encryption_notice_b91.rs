#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::policy::{Policy, Scheme};
use id_groups::encryption::notice::{NO_SCHEME, SCHEME_KEY, metadata, scheme_value, status};

#[test]
fn default_policy_reports_no_scheme_in_value_metadata_and_status() {
    let policy = Policy::default();
    assert_eq!(scheme_value(&policy), NO_SCHEME);
    assert_eq!(metadata(&policy), vec![(SCHEME_KEY, NO_SCHEME.to_owned())]);
    assert_eq!(status(&policy), format!("{SCHEME_KEY}: {NO_SCHEME}"));
}

#[test]
fn configured_scheme_formats_name_and_version() {
    let policy = Policy {
        scheme: Some(Scheme {
            name: "data-scheme".to_owned(),
            version: 2,
        }),
        ..Policy::default()
    };
    assert_eq!(scheme_value(&policy), "data-scheme v2");
    assert_eq!(
        metadata(&policy),
        vec![(SCHEME_KEY, "data-scheme v2".to_owned())]
    );
    assert_eq!(status(&policy), "scheme: data-scheme v2");
}

#[test]
fn different_scheme_versions_produce_distinct_status_lines() {
    let v1 = Policy {
        scheme: Some(Scheme {
            name: "data-scheme".to_owned(),
            version: 1,
        }),
        ..Policy::default()
    };
    let v3 = Policy {
        scheme: Some(Scheme {
            name: "data-scheme".to_owned(),
            version: 3,
        }),
        ..Policy::default()
    };
    assert_ne!(status(&v1), status(&v3));
}
