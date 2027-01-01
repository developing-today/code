//! Contract tests for `WANTS_PROTOCOL.md` §5.2 (`Save refusals and evaluation` — all 11
//! `LockError::code()` stable refusal codes and `parse_lock_doc` atom validation refusals):
//! - All 11 `LockError` variants map to their exact `lock.*` refusal codes
//! - `parse_lock_doc` rejects `not` wrapping `scope` or `lock` (`lock.negated_presented_fact`),
//!   non-64-hex `key` (`lock.bad_key`), and unknown `scope` (`lock.unknown_scope`)
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{LockError, LockRef, Verb, parse_lock_doc};

#[test]
fn all_eleven_lock_error_variants_match_stable_refusal_codes() {
    let cases = [
        (LockError::Parse("bad".into()), "lock.parse"),
        (LockError::TooLarge, "lock.too_large"),
        (LockError::UnknownVerb("fly".into()), "lock.unknown_verb"),
        (LockError::TooDeep, "lock.too_deep"),
        (LockError::TooManyNodes, "lock.too_many_nodes"),
        (LockError::BadName, "lock.bad_name"),
        (LockError::BadKey("xyz".into()), "lock.bad_key"),
        (
            LockError::UnknownScope("bogus".into()),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (
            LockError::Cycle(LockRef {
                domain: "world".into(),
                verb: Verb::Enter,
            }),
            "lock.cycle",
        ),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];

    for (err, expected) in cases {
        assert_eq!(err.code(), expected);
    }
}

#[test]
fn parse_lock_doc_rejects_negated_scope_or_lock_bad_key_and_unknown_scope() {
    let negated_scope = "[lock.enter]\nnot = { scope = \"join\" }\n";
    assert!(matches!(
        parse_lock_doc(negated_scope),
        Err(LockError::NegatedPresentedFact)
    ));

    let negated_lock = "[lock.enter]\nnot = { lock = { domain = \"world\", verb = \"speak\" } }\n";
    assert!(matches!(
        parse_lock_doc(negated_lock),
        Err(LockError::NegatedPresentedFact)
    ));

    let bad_key = "[lock.enter]\nkey = \"not-64-hex\"\n";
    assert!(matches!(parse_lock_doc(bad_key), Err(LockError::BadKey(_))));

    let unknown_scope = "[lock.enter]\nscope = \"nonexistent\"\n";
    assert!(matches!(
        parse_lock_doc(unknown_scope),
        Err(LockError::UnknownScope(_))
    ));
}
