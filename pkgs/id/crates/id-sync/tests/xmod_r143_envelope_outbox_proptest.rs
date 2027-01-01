//! Property-based tests for `envelope_outbox` (`Outbox`, `Entry`, `Outcome`, `Finish`).

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome};
use proptest::prelude::*;
use tempfile::tempdir;

fn to_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Current production `Outbox::enqueue` validates the target with
/// `check_target` (envelope_outbox.rs:840): it must parse as an endpoint
/// ticket or a bare node ID. Production's own tests use a node-ID string
/// (envelope_outbox.rs:1006-1008 `target()`); the old literal
/// "target-node" is refused by design.
fn target() -> String {
    to_hex_lower(
        &SigningKey::from_bytes(&[7u8; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn make_envelope(seed: [u8; 32], at: u64) -> Option<Envelope> {
    let key = SigningKey::from_bytes(&seed);
    let from = to_hex_lower(&key.verifying_key().to_bytes());
    Envelope::signed(
        &key,
        EnvelopeKind::FriendRequest,
        &from,
        "recipient-peer",
        "world-alpha",
        None,
        at,
    )
    .ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn outbox_enqueue_withdraw_and_count_conservation(
        seed in any::<[u8; 32]>(),
        count in 1usize..6usize,
        withdraw_idx in 0usize..6usize,
        now in 0u64..100_000u64,
    ) {
        let dir_res = tempdir();
        prop_assert!(dir_res.is_ok());
        if let Ok(dir) = dir_res {
            let path = dir.path().join("outbox.jsonl");
            let open_res = Outbox::open(&path);
            prop_assert!(open_res.is_ok());
            if let Ok(mut outbox) = open_res {
                prop_assert!(outbox.is_empty());
                prop_assert_eq!(outbox.len(), 0);

                let mut ids = Vec::with_capacity(count);
                for i in 0..count {
                    if let Some(env) = make_envelope(seed, now.saturating_add(i as u64)) {
                        let id = env.id.clone();
                        prop_assert!(outbox.enqueue(&target(), env).is_ok());
                        ids.push(id);
                    }
                }

                prop_assert_eq!(outbox.len(), ids.len());
                prop_assert_eq!(outbox.pending_count(), ids.len());
                prop_assert_eq!(outbox.finished_count(), 0);
                prop_assert_eq!(outbox.due_count(now), ids.len());
                prop_assert_eq!(outbox.due(now).len(), ids.len());

                if !ids.is_empty() {
                    let chosen = &ids[withdraw_idx % ids.len()];
                    prop_assert!(outbox.withdraw(chosen).is_ok());
                    prop_assert!(outbox.withdraw(chosen).is_err());
                    prop_assert!(outbox.entry(chosen).is_none());
                    prop_assert_eq!(outbox.len(), ids.len() - 1);
                    prop_assert_eq!(outbox.pending_count(), ids.len() - 1);
                }
            }
        }
    }

    #[test]
    fn outbox_retry_backoff_and_max_attempts_gave_up(
        seed in any::<[u8; 32]>(),
        start_now in 1_000u64..10_000_000u64,
    ) {
        let dir_res = tempdir();
        prop_assert!(dir_res.is_ok());
        if let Ok(dir) = dir_res {
            let path = dir.path().join("outbox.jsonl");
            if let (Ok(mut outbox), Some(env)) = (Outbox::open(&path), make_envelope(seed, start_now)) {
                let id = env.id.clone();
                prop_assert!(outbox.enqueue(&target(), env).is_ok());

                let mut clock = start_now;
                for attempt in 1..MAX_ATTEMPTS {
                    prop_assert!(
                        outbox
                            .record(&id, clock, Outcome::Retry(String::from("transient")))
                            .is_ok()
                    );
                    if let Some(entry) = outbox.entry(&id) {
                        prop_assert_eq!(entry.attempts, attempt);
                        prop_assert!(!entry.is_finished());
                        prop_assert!(!entry.is_due(clock));
                        prop_assert!(entry.next_at > clock);
                        prop_assert!(entry.is_due(entry.next_at));
                        clock = entry.next_at;
                    } else {
                        prop_assert!(false, "entry disappeared during retries");
                    }
                    // Cannot withdraw after an attempt was made.
                    prop_assert!(outbox.withdraw(&id).is_err());
                }

                // Final retry attempt hits MAX_ATTEMPTS -> Finish::GaveUp.
                prop_assert!(
                    outbox
                        .record(&id, clock, Outcome::Retry(String::from("final fail")))
                        .is_ok()
                );
                if let Some(entry) = outbox.entry(&id) {
                    prop_assert_eq!(entry.attempts, MAX_ATTEMPTS);
                    prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
                    prop_assert!(entry.is_finished());
                    prop_assert!(!entry.is_due(u64::MAX));
                }
                prop_assert_eq!(outbox.pending_count(), 0);
                prop_assert_eq!(outbox.finished_count(), 1);
                prop_assert!(outbox.record(&id, clock, Outcome::Delivered).is_err());
            }
        }
    }

    #[test]
    fn outbox_terminal_outcomes_persist_across_reopen(
        seed in any::<[u8; 32]>(),
        delivered in any::<bool>(),
        now in 1_000u64..1_000_000u64,
    ) {
        let dir_res = tempdir();
        prop_assert!(dir_res.is_ok());
        if let Ok(dir) = dir_res {
            let path = dir.path().join("outbox.jsonl");
            if let (Ok(mut outbox), Some(env)) = (Outbox::open(&path), make_envelope(seed, now)) {
                let id = env.id.clone();
                prop_assert!(outbox.enqueue(&target(), env).is_ok());

                let outcome = if delivered {
                    Outcome::Delivered
                } else {
                    Outcome::Refused(String::from("rejected"))
                };
                let expected_finish = if delivered {
                    Finish::Delivered
                } else {
                    Finish::Refused
                };

                prop_assert!(outbox.record(&id, now, outcome).is_ok());
                prop_assert_eq!(outbox.pending_count() + outbox.finished_count(), outbox.len());
                drop(outbox);

                let reopened = Outbox::open(&path);
                prop_assert!(reopened.is_ok());
                if let Ok(replayed) = reopened {
                    prop_assert_eq!(replayed.len(), 1);
                    prop_assert_eq!(replayed.pending_count(), 0);
                    prop_assert_eq!(replayed.finished_count(), 1);
                    prop_assert_eq!(replayed.due_count(u64::MAX), 0);
                    if let Some(entry) = replayed.entry(&id) {
                        prop_assert_eq!(entry.finish, Some(expected_finish));
                        prop_assert_eq!(entry.attempts, 1);
                    } else {
                        prop_assert!(false, "finished entry missing after reopen");
                    }
                }
            }
        }
    }
}
