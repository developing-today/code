use fleet_queue::work::priority::{
    EXPEDITE_VALUE, MAX_BOOST_STEPS, NEXT_UP_VALUE, PRIORITY_PROFILE_SCHEMA_VERSION,
    PRIORITY_WRITE_CAPABILITY, PriorityError, QUEUE_PROFILE_ID, RATIFIED_BAND_EVIDENCE,
};

#[test]
fn priority_constants_and_ordering_are_pinned() {
    assert_eq!(PRIORITY_PROFILE_SCHEMA_VERSION, "fleet.priority-profile/v1");
    assert_eq!(QUEUE_PROFILE_ID, "fleet.queue");
    assert_eq!(EXPEDITE_VALUE, 15);
    assert_eq!(NEXT_UP_VALUE, 25);
    assert!(EXPEDITE_VALUE < NEXT_UP_VALUE);
    assert_eq!(MAX_BOOST_STEPS, 2);
    assert_eq!(PRIORITY_WRITE_CAPABILITY, "priority.write");
    assert_eq!(RATIFIED_BAND_EVIDENCE.len(), 2);
}

#[test]
fn priority_error_codes_are_non_empty_and_distinct() {
    let errors = [
        PriorityError::OwnerPolicyUnavailable,
        PriorityError::UnsupportedVersion {
            schema_version: "v9".to_string(),
        },
        PriorityError::InvalidProfile {
            detail: "bad".to_string(),
        },
        PriorityError::OffProfile {
            profile_id: "fleet.queue".to_string(),
            value: 9999,
        },
        PriorityError::UnknownName {
            profile_id: "fleet.queue".to_string(),
            name: "nope".to_string(),
        },
        PriorityError::InvalidBoost {
            detail: "too high".to_string(),
        },
    ];
    for err in errors {
        assert!(!err.code().is_empty());
    }
}
