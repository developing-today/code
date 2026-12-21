//! Contract tests for the RFC 7797 "b64"/"crit" pre-signature
//! gate (issue #25049).
//! Oracles: RFC 7797 §3 ("b64" MUST be in "crit" when the
//! parameter is used; the RFC 7797 Appendix A.1 protected header
//! {"alg":"HS256","b64":false,"crit":["b64"]} resolves to the
//! unencoded mode) and RFC 7515 §4.3 ("crit" entries MUST be
//! present, understood, non-empty, and occur at most once).

use idp_provider::jws_b64::{
    B64CritError, B64Mode, EndpointProfile, ProtectedHeaderFacts, verify_b64_crit,
};

fn facts<'a>(b64: Option<bool>, crit: &'a [&'a str]) -> ProtectedHeaderFacts<'a> {
    ProtectedHeaderFacts { b64, crit }
}

#[test]
fn rfc7797_appendix_a1_header_resolves_unencoded() {
    // RFC 7797 Appendix A.1 protected header facts:
    // {"alg":"HS256","b64":false,"crit":["b64"]}.
    let mode = verify_b64_crit(facts(Some(false), &["b64"]), EndpointProfile::Either, &[])
        .expect("declared unencoded payload must pass the gate");
    assert_eq!(mode, B64Mode::Unencoded);
}

#[test]
fn b64_present_without_crit_is_rejected_before_signature() {
    // The issue's core case: a verifier supporting b64:false must
    // reject a token that omits "b64" from "crit".
    assert_eq!(
        verify_b64_crit(facts(Some(false), &[]), EndpointProfile::Either, &[]),
        Err(B64CritError::MissingB64InCrit)
    );
    assert_eq!(
        verify_b64_crit(facts(Some(true), &[]), EndpointProfile::Either, &[]),
        Err(B64CritError::MissingB64InCrit)
    );
}

#[test]
fn crit_listing_b64_without_the_parameter_is_rejected() {
    assert_eq!(
        verify_b64_crit(facts(None, &["b64"]), EndpointProfile::Either, &[]),
        Err(B64CritError::CritListsB64WithoutParam)
    );
}

#[test]
fn absent_b64_defaults_to_encoded() {
    let mode = verify_b64_crit(facts(None, &[]), EndpointProfile::EncodedOnly, &[])
        .expect("default encoded payload must pass an encoded profile");
    assert_eq!(mode, B64Mode::Encoded);
}

#[test]
fn explicit_b64_true_with_crit_resolves_encoded() {
    let mode = verify_b64_crit(facts(Some(true), &["b64"]), EndpointProfile::Either, &[])
        .expect("declared encoded payload must pass the gate");
    assert_eq!(mode, B64Mode::Encoded);
}

#[test]
fn profile_fixes_the_mode_per_endpoint() {
    // An encoded-only endpoint refuses an unencoded token even
    // when its crit declaration is well-formed, and vice versa.
    assert_eq!(
        verify_b64_crit(
            facts(Some(false), &["b64"]),
            EndpointProfile::EncodedOnly,
            &[]
        ),
        Err(B64CritError::ProfileMismatch {
            profile: EndpointProfile::EncodedOnly,
            resolved: B64Mode::Unencoded,
        })
    );
    assert_eq!(
        verify_b64_crit(facts(None, &[]), EndpointProfile::UnencodedOnly, &[]),
        Err(B64CritError::ProfileMismatch {
            profile: EndpointProfile::UnencodedOnly,
            resolved: B64Mode::Encoded,
        })
    );
    let mode = verify_b64_crit(
        facts(Some(false), &["b64"]),
        EndpointProfile::UnencodedOnly,
        &[],
    )
    .expect("unencoded token must pass an unencoded-only profile");
    assert_eq!(mode, B64Mode::Unencoded);
}

#[test]
fn crit_hygiene_empty_and_duplicate_entries_are_rejected() {
    assert_eq!(
        verify_b64_crit(facts(Some(false), &[""]), EndpointProfile::Either, &[]),
        Err(B64CritError::EmptyCritEntry)
    );
    assert_eq!(
        verify_b64_crit(
            facts(Some(false), &["b64", "b64"]),
            EndpointProfile::Either,
            &[]
        ),
        Err(B64CritError::DuplicateCritEntry("b64".to_string()))
    );
}

#[test]
fn unknown_crit_extension_is_rejected_unless_understood() {
    assert_eq!(
        verify_b64_crit(facts(None, &["exp2"]), EndpointProfile::Either, &[]),
        Err(B64CritError::UnknownCritEntry("exp2".to_string()))
    );
    let mode = verify_b64_crit(facts(None, &["exp2"]), EndpointProfile::Either, &["exp2"])
        .expect("an understood extension must not block the gate");
    assert_eq!(mode, B64Mode::Encoded);
}
