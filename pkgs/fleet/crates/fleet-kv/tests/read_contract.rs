#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::read::{CACHE_MAX_AGE_MS, Mark, ReadError, Source, now_ms};

#[test]
fn read_constants_sources_marks_and_errors() {
    assert_eq!(CACHE_MAX_AGE_MS, 1_000);
    assert!(now_ms() > 0);

    assert!(!Source::Local.to_string().is_empty());
    assert!(!Source::Central { version: 3 }.to_string().is_empty());
    assert!(
        !Source::Snapshot {
            version: 2,
            age_ms: 50
        }
        .to_string()
        .is_empty()
    );

    for mark in [
        Mark::Local,
        Mark::Central,
        Mark::Both,
        Mark::Masked,
        Mark::CentralMasked,
        Mark::ShadowedByLocal,
    ] {
        assert!(!mark.as_str().is_empty());
    }

    let unavail = ReadError::Unavailable("down".to_owned());
    assert!(unavail.is_unavailable());
    assert!(!unavail.code().is_empty());
}
