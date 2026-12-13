//! RFC 9745 (Deprecation header) + RFC 8594 (Sunset header)
//! contract tests (issue #24935). Oracles: RFC 9745 §2 — the
//! `Deprecation` value is a Structured Fields Date `@<unix-seconds>`;
//! RFC 9745 §3 — documentation via `Link rel="deprecation"`;
//! RFC 8594 §2 — the `Sunset` value is an HTTP-date; RFC 8594 §3 —
//! policy via `Link rel="sunset"`.

use idp_provider::deprecation::{DeprecationInfo, deprecation_value, imf_fixdate};

#[test]
fn deprecation_value_is_structured_field_date() {
    assert_eq!(deprecation_value(0), "@0");
    assert_eq!(deprecation_value(1_700_000_000), "@1700000000");
    // Pre-epoch deprecations keep the signed form.
    assert_eq!(deprecation_value(-1), "@-1");
}

#[test]
fn sunset_value_is_imf_fixdate() {
    // The RFC 9110 §5.6.7 example instant.
    assert_eq!(imf_fixdate(784_111_777), "Sun, 06 Nov 1994 08:49:37 GMT");
    // Epoch and a leap-day boundary.
    assert_eq!(imf_fixdate(0), "Thu, 01 Jan 1970 00:00:00 GMT");
    assert_eq!(imf_fixdate(951_782_400), "Tue, 29 Feb 2000 00:00:00 GMT");
    assert_eq!(imf_fixdate(1_700_000_000), "Tue, 14 Nov 2023 22:13:20 GMT");
}

#[test]
fn headers_pair_deprecation_sunset_and_links() {
    let info = DeprecationInfo {
        deprecated_at: 1_700_000_000,
        sunset_at: Some(1_800_000_000),
        deprecation_link: Some("https://example.com/deprecation".into()),
        sunset_link: Some("https://example.com/sunset".into()),
    };
    let headers = info.headers();
    assert_eq!(
        headers,
        vec![
            ("Deprecation".to_string(), "@1700000000".to_string()),
            (
                "Sunset".to_string(),
                "Fri, 15 Jan 2027 08:00:00 GMT".to_string()
            ),
            (
                "Link".to_string(),
                "<https://example.com/deprecation>; rel=\"deprecation\"".to_string()
            ),
            (
                "Link".to_string(),
                "<https://example.com/sunset>; rel=\"sunset\"".to_string()
            ),
        ]
    );
    assert!(info.is_consistent());
}

#[test]
fn headers_without_sunset_or_links_carry_deprecation_only() {
    let info = DeprecationInfo {
        deprecated_at: 42,
        sunset_at: None,
        deprecation_link: None,
        sunset_link: None,
    };
    assert_eq!(
        info.headers(),
        vec![("Deprecation".to_string(), "@42".to_string())]
    );
    assert!(info.is_consistent());
}

#[test]
fn sunset_before_deprecation_is_inconsistent() {
    let info = DeprecationInfo {
        deprecated_at: 200,
        sunset_at: Some(199),
        deprecation_link: None,
        sunset_link: None,
    };
    assert!(!info.is_consistent());
}
