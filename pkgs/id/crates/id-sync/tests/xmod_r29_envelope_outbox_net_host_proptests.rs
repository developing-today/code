//! Property-based tests for `envelope_outbox`, `envelope_net`, and `host` (Run 29).

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload, check_target,
};
use id_sync::host::{Availability, EnvelopeReceived};
use iroh_base::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

fn sample_envelope(id: String, from: String, to: String, audience: String, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from,
        to,
        audience,
        id,
        request: None,
        at,
        signature: "00".repeat(64),
    }
}

fn valid_target_from_seed(seed: [u8; 32]) -> String {
    let key = SecretKey::from_bytes(&seed);
    key.public().to_string()
}

proptest! {
    #[test]
    fn reply_json_roundtrips_all_variants(msg in "[a-zA-Z0-9 _.:-]{0,64}") {
        let variants = [
            Reply::Applied,
            Reply::Duplicate,
            Reply::Refused { message: msg.clone() },
            Reply::Retry { message: msg.clone() },
        ];
        for reply in variants {
            let encoded = serde_json::to_string(&reply)?;
            let decoded: Reply = serde_json::from_str(&encoded)?;
            match (&reply, &decoded) {
                (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
                (Reply::Refused { message: a }, Reply::Refused { message: b })
                | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                    prop_assert_eq!(a, b);
                }
                _ => prop_assert!(false, "variant mismatch after JSON round-trip"),
            }
        }
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
    }

    #[test]
    fn finish_json_roundtrips(choice in 0u8..3) {
        let finish = match choice {
            0 => Finish::Delivered,
            1 => Finish::Refused,
            _ => Finish::GaveUp,
        };
        let json = serde_json::to_string(&finish)?;
        let parsed: Finish = serde_json::from_str(&json)?;
        prop_assert_eq!(parsed, finish);
    }

    #[test]
    fn check_target_accepts_valid_endpoint_id_and_rejects_garbage(
        seed in any::<[u8; 32]>(),
        bad in "[^a-zA-Z0-9]{1,24}"
    ) {
        let valid = valid_target_from_seed(seed);
        let addr = check_target(&valid).map_err(|err| TestCaseError::fail(format!("valid EndpointId must parse: {err:?}")))?;
        prop_assert_eq!(addr.id.to_string(), valid);
        prop_assert!(check_target(&bad).is_err());
    }

    #[test]
    fn payload_envelope_key_matches_id_regardless_of_target(
        id in "[a-z0-9-]{4,32}",
        target in "[a-z0-9]{4,32}",
        at in any::<u64>()
    ) {
        let env = sample_envelope(
            id.clone(),
            "alice".to_owned(),
            "bob".to_owned(),
            "world-1".to_owned(),
            at,
        );
        let payload = Payload::Envelope(env);
        prop_assert_eq!(payload.key(&target), id);
    }

    #[test]
    fn outbox_enqueue_withdraw_and_reopen_invariants(
        seed in any::<[u8; 32]>(),
        env_id in "[a-z0-9]{6,20}",
        now in 1_000u64..1_000_000_000
    ) {
        let dir = tempdir()?;
        let journal = dir.path().join("outbox.jsonl");
        let target = valid_target_from_seed(seed);
        let env = sample_envelope(
            env_id.clone(),
            "alice".to_owned(),
            "bob".to_owned(),
            "world-1".to_owned(),
            now,
        );

        let mut outbox = Outbox::open(&journal).map_err(|err| TestCaseError::fail(format!("open empty outbox: {err:?}")))?;
        outbox.enqueue(&target, env).map_err(|err| TestCaseError::fail(format!("enqueue valid envelope: {err:?}")))?;
        let due = outbox.due(now);
        prop_assert!(due.contains(&env_id));

        let entry = outbox.entry(&env_id).ok_or_else(|| TestCaseError::fail("queued entry must exist"))?;
        prop_assert_eq!(entry.attempts, 0);
        prop_assert_eq!(entry.finish, None);

        outbox.withdraw(&env_id).map_err(|err| TestCaseError::fail(format!("unattempted entry can be withdrawn: {err:?}")))?;
        prop_assert!(outbox.entry(&env_id).is_none());

        let reopened = Outbox::open(&journal).map_err(|err| TestCaseError::fail(format!("reopen outbox: {err:?}")))?;
        prop_assert!(reopened.entry(&env_id).is_none());
    }

    #[test]
    fn outbox_retry_backoff_and_gave_up_boundary(
        seed in any::<[u8; 32]>(),
        env_id in "[a-z0-9]{6,20}",
        base_now in 1_000_000u64..10_000_000,
        err_msg in "[a-z ]{1,24}"
    ) {
        let dir = tempdir()?;
        let journal = dir.path().join("outbox.jsonl");
        let target = valid_target_from_seed(seed);
        let env = sample_envelope(
            env_id.clone(),
            "alice".to_owned(),
            "bob".to_owned(),
            "world-1".to_owned(),
            base_now,
        );

        let mut outbox = Outbox::open(&journal).map_err(|err| TestCaseError::fail(format!("open: {err:?}")))?;
        outbox.enqueue(&target, env).map_err(|err| TestCaseError::fail(format!("enqueue: {err:?}")))?;

        let mut now = base_now;
        for attempt in 1..=MAX_ATTEMPTS {
            outbox
                .record(&env_id, now, Outcome::Retry(err_msg.clone()))
                .map_err(|err| TestCaseError::fail(format!("record retry: {err:?}")))?;
            let entry = outbox.entry(&env_id).ok_or_else(|| TestCaseError::fail("entry present"))?;
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert_eq!(entry.last_error.as_deref(), Some(err_msg.as_str()));
            if attempt < MAX_ATTEMPTS {
                prop_assert_eq!(entry.finish, None);
                prop_assert!(entry.next_at > now);
                let next_at = entry.next_at;
                prop_assert!(outbox.withdraw(&env_id).is_err());
                now = next_at;
            } else {
                prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
                prop_assert!(outbox.record(&env_id, now, Outcome::Delivered).is_err());
            }
        }

        let reopened = Outbox::open(&journal).map_err(|err| TestCaseError::fail(format!("reopen: {err:?}")))?;
        let persisted = reopened.entry(&env_id).ok_or_else(|| TestCaseError::fail("finished entry persisted"))?;
        prop_assert_eq!(persisted.finish, Some(Finish::GaveUp));
        prop_assert_eq!(persisted.attempts, MAX_ATTEMPTS);
        prop_assert!(MAX_FINISHED_ENTRIES > 0);
    }

    #[test]
    fn host_availability_and_envelope_received_invariants(applied in any::<bool>(), busy in any::<bool>()) {
        let recv = if applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        let avail = if busy {
            Availability::Busy
        } else {
            Availability::Available(Some(recv))
        };
        let rendered = format!("{avail:?}");
        prop_assert!(!rendered.is_empty());
        match avail {
            Availability::Busy => prop_assert!(busy),
            Availability::Available(Some(r)) => prop_assert_eq!(r, recv),
            Availability::Available(None) => prop_assert!(false, "unexpected None"),
        }
    }
}
