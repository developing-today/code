//! RFC 7797 `b64` verifier policy tests (issue #25049).
//! Oracle: RFC 7797 §3 + RFC 7515 §4.3 — `b64` must be a
//! boolean, `"b64"` must be in `crit` when the parameter is
//! used and must not be in `crit` when it is absent, unknown
//! `crit` extensions are refusals, and the header's effective
//! mode (absent = `true`) must match the endpoint profile's
//! fixed mode.

use idp_provider::jws_b64::{evaluate, Problem};
use serde_json::json;

#[test]
fn plain_header_without_b64_passes_without_profile() {
    assert_eq!(
        evaluate(&json!({"alg": "RS256"}), None),
        Vec::<Problem>::new()
    );
}

#[test]
fn b64_false_with_crit_passes() {
    let header = json!({"alg": "RS256", "b64": false, "crit": ["b64"]});
    assert_eq!(evaluate(&header, None), Vec::<Problem>::new());
    assert_eq!(evaluate(&header, Some(false)), Vec::<Problem>::new());
}

#[test]
fn b64_without_crit_is_refused() {
    let header = json!({"alg": "RS256", "b64": false});
    assert_eq!(evaluate(&header, None), vec![Problem::B64NotInCrit]);
}

#[test]
fn crit_listing_b64_without_the_parameter_is_refused() {
    let header = json!({"alg": "RS256", "crit": ["b64"]});
    assert_eq!(
        evaluate(&header, None),
        vec![Problem::B64InCritButParameterAbsent]
    );
}

#[test]
fn non_boolean_b64_is_refused() {
    let header = json!({"alg": "RS256", "b64": "false", "crit": ["b64"]});
    assert_eq!(
        evaluate(&header, None),
        vec![Problem::B64NotBoolean("\"false\"".to_string())]
    );
}

#[test]
fn crit_must_be_an_array() {
    let header = json!({"alg": "RS256", "b64": false, "crit": "b64"});
    assert_eq!(
        evaluate(&header, None),
        vec![Problem::CritNotAnArray, Problem::B64NotInCrit]
    );
}

#[test]
fn unknown_crit_extension_is_refused() {
    let header = json!({"alg": "RS256", "crit": ["exp"]});
    assert_eq!(
        evaluate(&header, None),
        vec![Problem::UnknownCritExtension("exp".to_string())]
    );
}

#[test]
fn detached_profile_rejects_encoded_headers() {
    // Absent `b64` means the RFC 7797 default (encoded), so a
    // detached-payload endpoint must refuse a plain header.
    assert_eq!(
        evaluate(&json!({"alg": "RS256"}), Some(false)),
        vec![Problem::ProfileB64Mismatch {
            expected: false,
            actual: true,
        }]
    );
    let header = json!({"alg": "RS256", "b64": true, "crit": ["b64"]});
    assert_eq!(
        evaluate(&header, Some(false)),
        vec![Problem::ProfileB64Mismatch {
            expected: false,
            actual: true,
        }]
    );
}

#[test]
fn encoded_profile_rejects_b64_false() {
    let header = json!({"alg": "RS256", "b64": false, "crit": ["b64"]});
    assert_eq!(
        evaluate(&header, Some(true)),
        vec![Problem::ProfileB64Mismatch {
            expected: true,
            actual: false,
        }]
    );
}
