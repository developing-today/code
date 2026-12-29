#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `envelope_outbox`, `relay_ingest`, and `announcement_relay`.
//! Refs #4406, #20785.

use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, check_target};
use id_sync::relay_ingest::RelayIngestMetrics;
use proptest::prelude::*;

fn make_envelope(id: &str, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from: "alice".to_owned(),
        to: "bob".to_owned(),
        audience: "club".to_owned(),
        id: id.to_owned(),
        request: None,
        at,
        signature: "00".to_owned(),
    }
}

fn valid_target(seed: [u8; 32]) -> String {
    iroh::SecretKey::from_bytes(&seed).public().to_string()
}

proptest! {
    #[test]
    fn outbox_retry_reaches_gave_up_at_max_attempts_and_persists_across_reopen(
        key_seed in any::<[u8; 32]>(),
        base_now in 1_000_000u64..10_000_000,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(key_seed);
        prop_assert!(check_target(&target).is_ok());

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, make_envelope("env-retry", base_now)).unwrap();
        prop_assert_eq!(outbox.due(base_now), vec!["env-retry".to_owned()]);

        let mut now = base_now;
        for attempt in 1..=MAX_ATTEMPTS {
            outbox
                .record("env-retry", now, Outcome::Retry(format!("transient-{attempt}")))
                .unwrap();
            let entry = outbox.entry("env-retry").unwrap();
            prop_assert_eq!(entry.attempts, attempt);
            if attempt < MAX_ATTEMPTS {
                prop_assert_eq!(entry.finish, None);
                prop_assert!(entry.next_at >= now);
                now = entry.next_at;
            } else {
                prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
                prop_assert!(outbox.due(u64::MAX).is_empty());
            }
        }

        // Reopening the journal preserves the finished state.
        let reopened = Outbox::open(&path).unwrap();
        let entry = reopened.entry("env-retry").unwrap();
        prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
        prop_assert_eq!(entry.attempts, MAX_ATTEMPTS);
    }

    #[test]
    fn outbox_withdraw_succeeds_before_attempt_and_fails_after_attempt(
        key_seed in any::<[u8; 32]>(),
        now in 1_000u64..1_000_000,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(key_seed);

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, make_envelope("env-w1", now)).unwrap();
        outbox.withdraw("env-w1").unwrap();
        prop_assert!(outbox.entry("env-w1").is_none());

        outbox.enqueue(&target, make_envelope("env-w2", now)).unwrap();
        outbox
            .record("env-w2", now, Outcome::Retry("net".to_owned()))
            .unwrap();
        prop_assert!(outbox.withdraw("env-w2").is_err());
    }

    #[test]
    fn relay_ingest_metrics_totals_saturate_without_overflow(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
        let m = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        let expected_refused = decode_refused
            .saturating_add(boundary_refused)
            .saturating_add(gate_refused);
        let expected_total = forwarded
            .saturating_add(duplicates)
            .saturating_add(expected_refused);
        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_total);
        prop_assert!(m.total_received() >= m.total_refused());
    }

    #[test]
    fn announcement_relay_sinks_normalize_slashes_and_reject_duplicates_and_bad_schemes(
        slashes in 0usize..5,
        host_idx in 0u8..16,
    ) {
        let suffix = "/".repeat(slashes);
        let base = format!("https://relay-{host_idx}.example.com/pkarr{suffix}");
        let expected = format!("https://relay-{host_idx}.example.com/pkarr");
        let sinks = RelaySinks::new([base.clone()]).unwrap();
        prop_assert_eq!(sinks.bases(), &[expected.clone()]);

        // Duplicate after slash normalization is rejected.
        prop_assert!(RelaySinks::new([base, expected]).is_err());

        // Non-http(s) scheme or query/fragment is rejected.
        prop_assert!(RelaySinks::new(["ftp://relay.example.com/pkarr"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example.com/pkarr?x=1"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example.com/pkarr#frag"]).is_err());
    }

    #[test]
    fn publish_report_predicates_match_outcome_variants(
        has_accepted in any::<bool>(),
        has_stale in any::<bool>(),
        has_refused in any::<bool>(),
        has_unreachable in any::<bool>(),
    ) {
        let mut outcomes = Vec::new();
        if has_accepted {
            outcomes.push(("r1".to_owned(), SinkOutcome::Accepted));
        }
        if has_stale {
            outcomes.push(("r2".to_owned(), SinkOutcome::Stale));
        }
        if has_refused {
            outcomes.push((
                "r3".to_owned(),
                SinkOutcome::Refused {
                    status: 500,
                    message: "err".to_owned(),
                },
            ));
        }
        if has_unreachable {
            outcomes.push((
                "r4".to_owned(),
                SinkOutcome::Unreachable {
                    error: "timeout".to_owned(),
                },
            ));
        }
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), has_accepted);
        prop_assert_eq!(report.contested(), has_stale);
    }
}
