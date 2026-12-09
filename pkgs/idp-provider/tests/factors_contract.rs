#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::factors::{
    EVENT_CHANGE, EVENT_CLEAR, EVENT_SET, Evaluation, Factor, FactorPolicy, FactorRef,
    PENDING_AUTH_TTL_SECS, Slot, evaluate, validate_slots,
};

#[test]
fn factor_ref_parse_format_and_validation() {
    assert!(PENDING_AUTH_TTL_SECS > 0);
    assert_ne!(EVENT_SET, EVENT_CHANGE);
    assert_ne!(EVENT_SET, EVENT_CLEAR);
    assert_eq!(Slot::A.as_str(), "a");
    assert_eq!(Slot::B.as_str(), "b");

    let gh = FactorRef::parse("provider:github").unwrap();
    assert_eq!(gh.as_string(), "provider:github");
    assert_eq!(gh.provider(), Some("github"));
    assert!(!gh.is_passkey());

    let pk = FactorRef::parse("passkey:any").unwrap();
    assert!(pk.is_passkey());
    assert!(pk.provider().is_none());

    assert!(validate_slots(&gh, &pk).is_ok());
    assert!(validate_slots(&gh, &gh).is_err());
    assert!(FactorRef::parse("unknown:foo").is_err());
}

#[test]
fn evaluate_progresses_from_need_second_to_complete() {
    let slot_a = FactorRef::parse("provider:github").unwrap();
    let slot_b = FactorRef::parse("passkey:any").unwrap();
    let policy = FactorPolicy {
        account_id: "acct-1".to_owned(),
        slot_a: slot_a.clone(),
        slot_b: slot_b.clone(),
        updated_at: 1_700_000_000,
    };
    assert_eq!(policy.other(Slot::A), &slot_b);
    assert_eq!(policy.other(Slot::B), &slot_a);

    let f_gh = Factor::provider("github", "octocat");
    let f_pk = Factor::passkey("cred-1");
    assert!(!f_gh.key().is_empty());
    assert!(!f_pk.key().is_empty());

    assert!(matches!(
        evaluate(&policy, std::slice::from_ref(&f_gh)),
        Evaluation::NeedSecond { filled: Slot::A }
    ));
    assert!(matches!(
        evaluate(&policy, &[f_gh, f_pk]),
        Evaluation::Complete
    ));
    assert!(matches!(
        evaluate(&policy, &[]),
        Evaluation::Denied { .. }
    ));
}
