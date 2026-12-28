//! Property-based tests for `world_cache_pins::PinLedger` quota, grace-window,
//! sweep, and revocation invariants (`id-worlds` audit wave 53, Refs #20785).

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pin_ledger_enforces_quota_ownership_and_grace_window_sweep(
        grace_secs in 0u64..10_000,
        quota in 1u64..100_000,
        bytes in 1u64..100_000,
        now in 10u64..100_000,
        term_len in 0u64..10_000,
        key in "[a-z][a-z0-9_-]{1,16}",
    ) {
        prop_assert!(DEFAULT_PIN_GRACE_SECS > 0);
        let until = now.saturating_add(term_len);

        let mut ledger = PinLedger::new(grace_secs);
        prop_assert_eq!(
            ledger.pin("alice", &key, bytes, now.saturating_sub(1), now),
            Err(PinRefusal::TermInPast)
        );
        prop_assert_eq!(
            ledger.pin("alice", &key, bytes, until, now),
            Err(PinRefusal::NoQuota)
        );

        ledger.set_quota("alice", quota);
        ledger.set_quota("bob", quota);

        let res = ledger.pin("alice", &key, bytes, until, now);
        if bytes > quota {
            prop_assert_eq!(
                res,
                Err(PinRefusal::OverQuota {
                    would_hold: bytes,
                    quota,
                })
            );
            prop_assert_eq!(ledger.usage("alice"), 0);
        } else {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(ledger.usage("alice"), bytes);
            prop_assert!(ledger.is_exempt(&key, until));
            prop_assert!(ledger.is_exempt(&key, until.saturating_add(grace_secs)));

            // Another pinner cannot hijack an active pin.
            prop_assert_eq!(
                ledger.pin("bob", &key, bytes, until, now),
                Err(PinRefusal::HeldByAnother("alice".to_owned()))
            );

            // Sweeping after term + grace demotes the pin cleanly.
            let after_grace = until.saturating_add(grace_secs).saturating_add(1);
            prop_assert!(!ledger.is_exempt(&key, after_grace));
            let demoted = ledger.sweep(after_grace);
            prop_assert_eq!(demoted, vec![key.clone()]);
            prop_assert_eq!(ledger.usage("alice"), 0);
            prop_assert!(!ledger.revoke(&key));
        }
    }

    #[test]
    fn pin_ledger_quota_reduction_always_restores_usage_within_new_quota(
        bytes_a in 1u64..5_000,
        bytes_b in 1u64..5_000,
        new_quota in 0u64..10_000,
    ) {
        let mut ledger = PinLedger::new(60);
        let initial_quota = bytes_a.saturating_add(bytes_b);
        ledger.set_quota("alice", initial_quota);
        prop_assert_eq!(ledger.pin("alice", "k1", bytes_a, 100, 10), Ok(()));
        prop_assert_eq!(ledger.pin("alice", "k2", bytes_b, 100, 10), Ok(()));
        ledger.note_hit("k2", 20);

        let _demoted = ledger.set_quota("alice", new_quota);
        prop_assert!(ledger.usage("alice") <= new_quota);
    }
}
