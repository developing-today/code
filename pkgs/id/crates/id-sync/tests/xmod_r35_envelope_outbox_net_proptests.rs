//! Property-based tests for `envelope_outbox` and `envelope_net` (`id-sync`).
//!
//! Run 35 (2026-12-23T17:03:28Z / 2026-12-23T11:03:28-06:00, Rank 1 `03104b0ac9eee6ec`).
//! Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::OpenOptions;
use std::io::Write as _;

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload, check_target};
use proptest::prelude::*;
use tempfile::tempdir;

fn make_envelope(id: String, from: String, to: String, audience: String, at: u64) -> Envelope {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `Outbox` persists enqueued envelopes across reopen, tolerates a torn tail line
    /// without losing prior committed records, and transitions cleanly through Retry,
    /// Delivered, Refused, and MAX_ATTEMPTS GaveUp.
    #[test]
    fn outbox_persistence_torn_tail_and_retry_lifecycle(
        id_a in "[a-z0-9]{8,20}",
        id_b in "[a-z0-9]{8,20}",
        from in "[a-z0-9]{4,12}",
        to in "[a-z0-9]{4,12}",
        aud in "[a-z0-9]{4,12}",
        at in 1_000_u64..1_000_000_u64,
        retries in 1_u32..=MAX_ATTEMPTS,
    ) {
        prop_assume!(id_a != id_b);
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

        let env_a = make_envelope(id_a.clone(), from.clone(), to.clone(), aud.clone(), at);
        let env_b = make_envelope(id_b.clone(), from, to, aud, at.saturating_add(1));
        let key_a = Payload::Envelope(env_a.clone()).key(target);
        let key_b = Payload::Envelope(env_b.clone()).key(target);

        {
            let mut ob = Outbox::open(&path).unwrap();
            ob.enqueue(target, env_a).unwrap();
            ob.enqueue(target, env_b).unwrap();
            let due = ob.due(at);
            prop_assert!(due.contains(&key_a));
            prop_assert!(due.contains(&key_b));
        }

        // Simulate a crash-truncated tail line (no trailing newline).
        {
            let mut f = OpenOptions::new().append(true).open(&path).unwrap();
            f.write_all(b"{\"partial_corrupt_record\":123").unwrap();
        }

        let mut ob = Outbox::open(&path).unwrap();
        prop_assert!(ob.entry(&key_a).is_some());
        prop_assert!(ob.entry(&key_b).is_some());

        // Deliver key_b immediately.
        ob.record(&key_b, at, Outcome::Delivered).unwrap();
        prop_assert_eq!(ob.entry(&key_b).unwrap().finish, Some(Finish::Delivered));
        prop_assert!(!ob.due(u64::MAX).contains(&key_b));

        // Retry key_a up to `retries` times and check monotonic backoff / GaveUp boundary.
        let mut now = at;
        for attempt in 1..=retries {
            ob.record(&key_a, now, Outcome::Retry(format!("err-{attempt}"))).unwrap();
            let entry = ob.entry(&key_a).unwrap();
            prop_assert_eq!(entry.attempts, attempt);
            if attempt >= MAX_ATTEMPTS {
                prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
                prop_assert!(!ob.due(u64::MAX).contains(&key_a));
            } else {
                prop_assert_eq!(entry.finish, None);
                prop_assert!(entry.next_at > now);
                now = entry.next_at;
            }
        }
    }

    /// `Outbox::withdraw` removes an entry so it is neither due nor present after reopen,
    /// and `Outcome::Refused` marks an entry terminal with `Finish::Refused`.
    #[test]
    fn outbox_withdraw_and_refused_are_terminal(
        id_a in "[a-z0-9]{8,20}",
        id_b in "[a-z0-9]{8,20}",
        reason in "[a-zA-Z0-9 _-]{1,40}",
        at in 1_000_u64..1_000_000_u64,
    ) {
        prop_assume!(id_a != id_b);
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

        let env_a = make_envelope(id_a, "alice".to_owned(), "bob".to_owned(), "world".to_owned(), at);
        let env_b = make_envelope(id_b, "alice".to_owned(), "bob".to_owned(), "world".to_owned(), at);
        let key_a = Payload::Envelope(env_a.clone()).key(target);
        let key_b = Payload::Envelope(env_b.clone()).key(target);

        let mut ob = Outbox::open(&path).unwrap();
        ob.enqueue(target, env_a).unwrap();
        ob.enqueue(target, env_b).unwrap();

        ob.withdraw(&key_a).unwrap();
        prop_assert!(ob.entry(&key_a).is_none());

        ob.record(&key_b, at, Outcome::Refused(reason.clone())).unwrap();
        let entry_b = ob.entry(&key_b).unwrap();
        prop_assert_eq!(entry_b.finish, Some(Finish::Refused));
        prop_assert_eq!(entry_b.last_error.as_deref(), Some(reason.as_str()));

        let reopened = Outbox::open(&path).unwrap();
        prop_assert!(reopened.entry(&key_a).is_none());
        prop_assert_eq!(reopened.entry(&key_b).unwrap().finish, Some(Finish::Refused));
    }

    /// `check_target` rejects arbitrary non-ticket / non-node-id strings cleanly without panicking.
    #[test]
    fn check_target_rejects_malformed_strings(bad in "not-a-ticket-[a-z0-9 ]{0,24}") {
        prop_assert!(check_target(&bad).is_err());
    }

    /// `envelope_net::Reply` JSON serialization round-trips across all four status variants
    /// and `ENVELOPE_ALPN` remains pinned to `/id-envelope/1`.
    #[test]
    fn envelope_net_reply_json_roundtrip(
        msg in "[a-zA-Z0-9 _.:/-]{0,64}",
        variant in 0_u8..4_u8,
    ) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: msg.clone() },
            _ => Reply::Retry { message: msg.clone() },
        };
        let json = serde_json::to_string(&reply).unwrap();
        let decoded: Reply = serde_json::from_str(&json).unwrap();
        match (reply, decoded) {
            (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
            (Reply::Refused { message: a }, Reply::Refused { message: b })
            | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                prop_assert_eq!(a, b);
            }
            (a, b) => prop_assert!(false, "variant mismatch: {a:?} vs {b:?}"),
        }
    }
}
