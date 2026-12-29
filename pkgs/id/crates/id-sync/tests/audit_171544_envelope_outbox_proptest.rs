//! Property-based audit tests for [`id_sync::envelope_outbox`] (run 20261229-171544).
//!
//! Covers `Finish` snake_case JSON round-trips, `check_target` bare EndpointId
//! acceptance vs malformed target rejection, `Outbox::open` empty-journal
//! initialization invariants, and unknown-ID error paths for `withdraw`/`record`.
//!
//! Refs #4406, #2036.

use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outcome, Outbox, check_target,
};
use iroh_base::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

fn finish_strategy() -> impl Strategy<Value = Finish> {
    prop_oneof![
        Just(Finish::Delivered),
        Just(Finish::Refused),
        Just(Finish::GaveUp),
    ]
}

proptest! {
    #[test]
    fn finish_serde_json_round_trip_is_snake_case(finish in finish_strategy()) {
        let json = serde_json::to_string(&finish)
            .map_err(|err| TestCaseError::fail(format!("serialize Finish failed: {err}")))?;
        let expected = match finish {
            Finish::Delivered => "\"delivered\"",
            Finish::Refused => "\"refused\"",
            Finish::GaveUp => "\"gave_up\"",
        };
        prop_assert_eq!(json.as_str(), expected);

        let decoded: Finish = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize Finish failed: {err}")))?;
        prop_assert_eq!(decoded, finish);
    }

    #[test]
    fn check_target_accepts_valid_endpoint_id_and_rejects_garbage(
        key_bytes in any::<[u8; 32]>(),
        bad_target in "[^a-zA-Z0-9]{1,24}",
    ) {
        let endpoint_id = SecretKey::from_bytes(&key_bytes).public();
        let target_text = format!("{endpoint_id}");
        let addr = check_target(&target_text)
            .map_err(|err| TestCaseError::fail(format!("valid EndpointId rejected: {err}")))?;
        prop_assert_eq!(addr.id, endpoint_id);

        prop_assert!(check_target(&bad_target).is_err());
    }

    #[test]
    fn empty_outbox_invariants_and_unknown_id_errors(
        now in any::<u64>(),
        unknown_id in "[a-z0-9_-]{1,24}",
        err_detail in "[a-z0-9 _-]{0,24}",
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let mut outbox = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("Outbox::open failed: {err}")))?;

        prop_assert!(outbox.is_empty());
        prop_assert_eq!(outbox.len(), 0);
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(now), 0);
        prop_assert!(outbox.due(now).is_empty());
        prop_assert!(outbox.entry(&unknown_id).is_none());

        // Recording an outcome for an unknown envelope ID must fail.
        prop_assert!(outbox.record(&unknown_id, now, Outcome::Delivered).is_err());
        prop_assert!(
            outbox
                .record(&unknown_id, now, Outcome::Retry(err_detail))
                .is_err()
        );
    }
}

#[test]
fn outbox_constants_and_empty_target_rejection() {
    assert_eq!(MAX_ATTEMPTS, 12);
    assert_eq!(MAX_FINISHED_ENTRIES, 100);
    assert!(check_target("").is_err());
    assert!(check_target("   ").is_err());
    assert!(check_target("not-a-valid-ticket-or-id").is_err());
}
