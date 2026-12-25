//! RFC 9110 §13.2.2 conditional-request conformance vectors
//! (code#24864): evaluation order If-Match -> If-Unmodified-Since
//! -> If-None-Match -> If-Modified-Since -> If-Range, weak vs.
//! strong ETag comparison, and 304 vs. 412 selection on GET/HEAD
//! vs. unsafe methods.

use idp_provider::conditional::{
    ETagList, EntityTag, PreconditionOutcome, Preconditions, evaluate, if_range_matches,
};

const LM: i64 = 1_700_000_000; // the resource's last-modified time

fn tag(s: &str) -> EntityTag {
    EntityTag::parse(s).expect("test vector tag parses")
}

fn cur() -> EntityTag {
    tag("\"v1\"")
}

fn pre(
    if_match: Option<&str>,
    ius: Option<i64>,
    if_none_match: Option<&str>,
    ims: Option<i64>,
) -> Preconditions {
    Preconditions {
        if_match: if_match.map(ETagList::parse),
        if_unmodified_since: ius,
        if_none_match: if_none_match.map(ETagList::parse),
        if_modified_since: ims,
    }
}

use PreconditionOutcome::*;

#[test]
fn etag_parse_and_comparison_rules() {
    let strong = tag("\"abc\"");
    let weak = tag("W/\"abc\"");
    assert!(!strong.weak && weak.weak);
    // Strong comparison: both non-weak AND opaque identical.
    assert!(strong.strong_eq(&tag("\"abc\"")));
    assert!(!strong.strong_eq(&weak));
    assert!(!weak.strong_eq(&weak));
    // Weak comparison: opaque identical, weakness ignored.
    assert!(strong.weak_eq(&weak));
    assert!(weak.weak_eq(&tag("\"abc\"")));
    assert!(!strong.weak_eq(&tag("\"abd\"")));
    // Malformed tags do not parse.
    assert!(EntityTag::parse("abc").is_none());
    assert!(EntityTag::parse("\"a\"b\"").is_none());
    assert!(EntityTag::parse("W/abc").is_none());
}

#[test]
fn no_preconditions_proceeds() {
    assert_eq!(
        evaluate("GET", &Preconditions::default(), Some(&cur()), Some(LM)),
        Proceed
    );
    assert_eq!(
        evaluate("PUT", &Preconditions::default(), None, None),
        Proceed
    );
}

#[test]
fn if_match_strong_semantics() {
    // Exact strong match passes.
    assert_eq!(
        evaluate(
            "PUT",
            &pre(Some("\"v1\""), None, None, None),
            Some(&cur()),
            Some(LM)
        ),
        Proceed
    );
    // A weak tag in If-Match can never strong-match -> 412.
    assert_eq!(
        evaluate(
            "PUT",
            &pre(Some("W/\"v1\""), None, None, None),
            Some(&cur()),
            Some(LM)
        ),
        PreconditionFailed
    );
    // `*` matches any current representation, and only a current one.
    assert_eq!(
        evaluate(
            "PUT",
            &pre(Some("*"), None, None, None),
            Some(&cur()),
            Some(LM)
        ),
        Proceed
    );
    assert_eq!(
        evaluate("PUT", &pre(Some("*"), None, None, None), None, None),
        PreconditionFailed
    );
    // List form: any one strong match is enough.
    assert_eq!(
        evaluate(
            "PUT",
            &pre(Some("\"old\", \"v1\""), None, None, None),
            Some(&cur()),
            Some(LM)
        ),
        Proceed
    );
}

#[test]
fn if_match_failure_beats_everything_else() {
    // §13.2.2 step 1: a failing If-Match yields 412 even when
    // If-None-Match would also match (which alone would be 304
    // on GET) and even when If-Modified-Since would pass.
    let p = pre(Some("\"other\""), None, Some("\"v1\""), Some(LM + 60));
    assert_eq!(
        evaluate("GET", &p, Some(&cur()), Some(LM)),
        PreconditionFailed
    );
}

#[test]
fn if_match_success_suppresses_if_unmodified_since() {
    // If-Match present and passing -> If-Unmodified-Since ignored,
    // even though the resource WAS modified after that date.
    let p = pre(Some("\"v1\""), Some(LM - 60), None, None);
    assert_eq!(evaluate("PUT", &p, Some(&cur()), Some(LM)), Proceed);
}

#[test]
fn if_unmodified_since_alone() {
    // Modified after the date -> 412; not modified -> proceed.
    assert_eq!(
        evaluate(
            "PUT",
            &pre(None, Some(LM - 1), None, None),
            Some(&cur()),
            Some(LM)
        ),
        PreconditionFailed
    );
    assert_eq!(
        evaluate(
            "PUT",
            &pre(None, Some(LM), None, None),
            Some(&cur()),
            Some(LM)
        ),
        Proceed
    );
}

#[test]
fn if_none_match_selects_304_for_get_head_412_for_unsafe() {
    let p = pre(None, None, Some("\"v1\""), None);
    assert_eq!(evaluate("GET", &p, Some(&cur()), Some(LM)), NotModified);
    assert_eq!(evaluate("HEAD", &p, Some(&cur()), Some(LM)), NotModified);
    assert_eq!(
        evaluate("PUT", &p, Some(&cur()), Some(LM)),
        PreconditionFailed
    );
    assert_eq!(
        evaluate("DELETE", &p, Some(&cur()), Some(LM)),
        PreconditionFailed
    );
    // Weak comparison: a weak tag in If-None-Match still matches.
    let pw = pre(None, None, Some("W/\"v1\""), None);
    assert_eq!(evaluate("GET", &pw, Some(&cur()), Some(LM)), NotModified);
    // `*` matches iff a current representation exists.
    let ps = pre(None, None, Some("*"), None);
    assert_eq!(evaluate("GET", &ps, Some(&cur()), Some(LM)), NotModified);
    assert_eq!(evaluate("GET", &ps, None, None), Proceed);
}

#[test]
fn if_none_match_non_match_suppresses_if_modified_since() {
    // If-None-Match present but not matching -> If-Modified-Since
    // is ignored, even though it alone would select 304.
    let p = pre(None, None, Some("\"other\""), Some(LM + 60));
    assert_eq!(evaluate("GET", &p, Some(&cur()), Some(LM)), Proceed);
}

#[test]
fn if_modified_since_alone() {
    // Unmodified since the date -> 304 on GET/HEAD only.
    let p = pre(None, None, None, Some(LM));
    assert_eq!(evaluate("GET", &p, Some(&cur()), Some(LM)), NotModified);
    assert_eq!(evaluate("HEAD", &p, Some(&cur()), Some(LM)), NotModified);
    // If-Modified-Since is ignored for unsafe methods.
    assert_eq!(evaluate("POST", &p, Some(&cur()), Some(LM)), Proceed);
    // Modified after the date -> proceed.
    let p2 = pre(None, None, None, Some(LM - 1));
    assert_eq!(evaluate("GET", &p2, Some(&cur()), Some(LM)), Proceed);
}

#[test]
fn precedence_ius_failure_beats_if_none_match() {
    // Step 2 (If-Unmodified-Since) is evaluated before step 3:
    // its failure is 412 even on a GET whose If-None-Match matches.
    let p = pre(None, Some(LM - 1), Some("\"v1\""), None);
    assert_eq!(
        evaluate("GET", &p, Some(&cur()), Some(LM)),
        PreconditionFailed
    );
}

#[test]
fn if_range_requires_strong_match_or_exact_date() {
    // Strong etag match keeps the range.
    assert!(if_range_matches(Some(&cur()), None, Some(&cur()), Some(LM)));
    // A weak If-Range tag NEVER matches, even with equal opaque tag.
    assert!(!if_range_matches(
        Some(&tag("W/\"v1\"")),
        None,
        Some(&cur()),
        Some(LM)
    ));
    // A different strong tag does not match.
    assert!(!if_range_matches(
        Some(&tag("\"v2\"")),
        None,
        Some(&cur()),
        Some(LM)
    ));
    // Date form: exact equality only.
    assert!(if_range_matches(None, Some(LM), Some(&cur()), Some(LM)));
    assert!(!if_range_matches(
        None,
        Some(LM - 1),
        Some(&cur()),
        Some(LM)
    ));
    // Absent If-Range: Range is processed normally.
    assert!(if_range_matches(None, None, Some(&cur()), Some(LM)));
}
