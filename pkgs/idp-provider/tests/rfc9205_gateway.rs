//! RFC 9205 (BCP 56) API gateway conformance tests (issue
//! #24970). Oracles: RFC 9205 §3 — explicit `Cache-Control` on
//! protocol responses, `Vary` naming every selecting request
//! header, errors reported with 4xx/5xx statuses rather than
//! 200 OK error envelopes; RFC 9110 §16.2.1 — the registered
//! status code set.

use idp_provider::rfc9205::{
    ResponseProfile, Violation, check_response, has_explicit_cache_control, is_error_status,
    is_registered_status, parse_cache_control,
};

fn profile(status: u16) -> ResponseProfile {
    ResponseProfile {
        status,
        cache_control: Some("no-store".to_string()),
        vary: Vec::new(),
        varies_by: Vec::new(),
        is_error_envelope: false,
    }
}

#[test]
fn registered_status_set_matches_rfc9110() {
    // One representative per registered run, plus the singletons.
    for status in [
        100u16, 101, 102, 103, 200, 201, 204, 208, 226, 300, 304, 305, 307, 308, 400, 404, 418,
        421, 426, 428, 429, 431, 451, 500, 503, 508, 510, 511,
    ] {
        assert!(is_registered_status(status), "{status} is registered");
    }
    // The gaps are not registered: 104+, 209–225, 227–299, 306,
    // 309–399, 419–420, 427, 430, 432–450, 452–499, 509, 512+.
    for status in [
        104u16, 199, 209, 225, 227, 299, 306, 309, 399, 419, 420, 427, 430, 432, 450, 452, 499,
        509, 512, 600,
    ] {
        assert!(!is_registered_status(status), "{status} is not registered");
    }
}

#[test]
fn error_statuses_are_exactly_4xx_and_5xx() {
    assert!(!is_error_status(200));
    assert!(!is_error_status(399));
    assert!(is_error_status(400));
    assert!(is_error_status(404));
    assert!(is_error_status(500));
    assert!(is_error_status(599));
    assert!(!is_error_status(600));
}

#[test]
fn cache_control_parser_reads_directives() {
    assert_eq!(
        parse_cache_control("max-age=60, public"),
        vec![
            ("max-age".to_string(), Some("60".to_string())),
            ("public".to_string(), None),
        ]
    );
    // Names are case-insensitive; quoted values are unquoted.
    assert_eq!(
        parse_cache_control("No-Store, max-age=\"30\""),
        vec![
            ("no-store".to_string(), None),
            ("max-age".to_string(), Some("30".to_string())),
        ]
    );
    assert!(parse_cache_control("").is_empty());
    assert!(parse_cache_control(" , ").is_empty());
}

#[test]
fn explicit_cache_control_requires_a_real_directive() {
    assert!(has_explicit_cache_control(Some("no-store")));
    assert!(has_explicit_cache_control(Some(
        "max-age=0, must-revalidate"
    )));
    assert!(!has_explicit_cache_control(None));
    assert!(!has_explicit_cache_control(Some("")));
    assert!(!has_explicit_cache_control(Some("  ")));
}

#[test]
fn conforming_response_passes() {
    // 200 OK, explicit no-store, nothing varies: conforming.
    assert_eq!(check_response(&profile(200)), Vec::<Violation>::new());
    // A registered error status carrying an error envelope, with
    // explicit cache control: conforming.
    let mut p = profile(404);
    p.is_error_envelope = true;
    assert_eq!(check_response(&p), Vec::<Violation>::new());
}

#[test]
fn missing_cache_control_is_a_violation() {
    let mut p = profile(200);
    p.cache_control = None;
    assert_eq!(check_response(&p), vec![Violation::MissingCacheControl]);
    // An empty header is as implicit as an absent one.
    p.cache_control = Some(String::new());
    assert_eq!(check_response(&p), vec![Violation::MissingCacheControl]);
}

#[test]
fn error_envelope_on_200_ok_is_a_violation() {
    let mut p = profile(200);
    p.is_error_envelope = true;
    assert_eq!(check_response(&p), vec![Violation::ErrorAsOk]);
    // A redirect carrying an error envelope is the same defect.
    p.status = 302;
    assert_eq!(check_response(&p), vec![Violation::ErrorAsOk]);
}

#[test]
fn unregistered_status_is_a_violation() {
    // 299 looks like success but is not a registered code.
    assert_eq!(
        check_response(&profile(299)),
        vec![Violation::UnregisteredStatus]
    );
    // 509 (unregistered gap in 5xx) likewise.
    assert_eq!(
        check_response(&profile(509)),
        vec![Violation::UnregisteredStatus]
    );
}

#[test]
fn vary_must_name_every_selecting_header() {
    let mut p = profile(200);
    p.varies_by = vec!["Accept".to_string(), "Accept-Language".to_string()];
    // No Vary at all: violation.
    assert_eq!(check_response(&p), vec![Violation::MissingVary]);
    // Partial Vary: still a violation.
    p.vary = vec!["Accept".to_string()];
    assert_eq!(check_response(&p), vec![Violation::MissingVary]);
    // Complete Vary (case-insensitive): conforming.
    p.vary = vec!["accept".to_string(), "Accept-Language".to_string()];
    assert_eq!(check_response(&p), Vec::<Violation>::new());
    // Vary: * covers every selecting header.
    p.vary = vec!["*".to_string()];
    assert_eq!(check_response(&p), Vec::<Violation>::new());
}

#[test]
fn violations_accumulate_in_rule_order() {
    // Unregistered status, error envelope on a non-error status,
    // no cache control, no Vary: all four rules fire, in order.
    let mut p = profile(299);
    p.cache_control = None;
    p.is_error_envelope = true;
    p.varies_by = vec!["Accept".to_string()];
    assert_eq!(
        check_response(&p),
        vec![
            Violation::UnregisteredStatus,
            Violation::ErrorAsOk,
            Violation::MissingCacheControl,
            Violation::MissingVary,
        ]
    );
}
