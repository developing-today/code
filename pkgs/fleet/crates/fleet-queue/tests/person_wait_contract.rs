#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_queue::person_wait::{
    HANDS_KINDS, MAX_ACTION_CHARS, PERSON_WAIT_CLASSES, PERSON_WAIT_CONDITION_KINDS, Wait, check,
    names_owner_wait,
};

#[test]
fn person_wait_constants_and_phrase_detection() {
    assert!(PERSON_WAIT_CLASSES.contains(&"user_decision"));
    assert!(PERSON_WAIT_CONDITION_KINDS.contains(&"person_answer"));
    assert!(HANDS_KINDS.contains(&"physical"));
    assert_eq!(MAX_ACTION_CHARS, 200);

    assert!(names_owner_wait("Blocked awaiting owner approval on rollout").is_some());
    assert!(names_owner_wait("Waiting for CI shard to finish").is_none());
}

#[test]
fn person_wait_check_enforces_hands_for_person_waits() {
    let non_person = Wait {
        reason_class: Some("ci-flake"),
        condition_kind: None,
        text: "Retrying flaky integration test",
        hands: None,
        action: None,
    };
    assert!(check(&non_person).unwrap().is_none());

    let missing_hands = Wait {
        reason_class: Some("user_decision"),
        condition_kind: None,
        text: "Waiting for owner decision",
        hands: None,
        action: None,
    };
    assert!(check(&missing_hands).is_err());

    let valid_hands = Wait {
        reason_class: Some("user_decision"),
        condition_kind: None,
        text: "Hardware token tap required",
        hands: Some("physical"),
        action: Some("Tap the YubiKey on the build host."),
    };
    let hands = check(&valid_hands).unwrap().unwrap();
    assert_eq!(hands.kind, "physical");
    assert_eq!(hands.action, "Tap the YubiKey on the build host.");
}
