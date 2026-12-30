//! Property-based tests for `world::admission_lease` and
//! `world::replication_receiver` open/admission invariants (`id-worlds`, Refs #20785).

use std::collections::BTreeSet;
use std::fs;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    ADMISSION_LEASE_VERSION, AdmissionLeaseError, DurableReceiver, MAX_ADMISSION_LEASE_DURATION_MS,
    REPLICA_JOURNAL_FILE, ReplicaAdmissionGate, SignedAdmissionLease,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,23}".prop_map(String::from)
}

proptest! {
    #[test]
    fn signed_admission_lease_issue_bounds_and_window_invariants(
        world_id in arb_world_id(),
        secret in any::<[u8; 32]>(),
        now_unix_ms in any::<u64>(),
        duration_ms in prop_oneof![
            Just(0_u64),
            1_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
            (MAX_ADMISSION_LEASE_DURATION_MS + 1)..=(MAX_ADMISSION_LEASE_DURATION_MS + 1_000_000),
        ],
    ) {
        let key = SigningKey::from_bytes(&secret);
        let pinned = *key.verifying_key().as_bytes();
        let issued = SignedAdmissionLease::issue(&world_id, &key, now_unix_ms, duration_ms);

        let should_succeed = duration_ms > 0
            && duration_ms <= MAX_ADMISSION_LEASE_DURATION_MS
            && now_unix_ms.checked_add(duration_ms).is_some();

        if !should_succeed {
            prop_assert!(issued.is_none());
        } else {
            let Some(lease) = issued else {
                return Err(TestCaseError::fail("expected valid lease to issue"));
            };
            prop_assert_eq!(lease.lease.version, ADMISSION_LEASE_VERSION);
            prop_assert_eq!(lease.lease.source, pinned);
            prop_assert_eq!(lease.lease.world_id.as_str(), world_id.as_str());
            prop_assert_eq!(lease.lease.duration_ms(), duration_ms);

            // Start of window is valid.
            prop_assert_eq!(lease.verify(pinned, &world_id, now_unix_ms), Ok(()));
            prop_assert!(lease.admits_new_spectator(pinned, &world_id, now_unix_ms));
            prop_assert!(!lease.is_expired(now_unix_ms));
            prop_assert_eq!(lease.remaining_ms(now_unix_ms), duration_ms);

            // Last millisecond inside window is valid.
            let last_valid = lease.lease.expires_at_unix_ms - 1;
            prop_assert_eq!(lease.verify(pinned, &world_id, last_valid), Ok(()));
            prop_assert_eq!(lease.remaining_ms(last_valid), 1);

            // Exact expiry boundary is expired.
            let expiry = lease.lease.expires_at_unix_ms;
            prop_assert_eq!(
                lease.verify(pinned, &world_id, expiry),
                Err(AdmissionLeaseError::Expired)
            );
            prop_assert!(!lease.admits_new_spectator(pinned, &world_id, expiry));
            prop_assert!(lease.is_expired(expiry));
            prop_assert_eq!(lease.remaining_ms(expiry), 0);

            // Before issued_at is NotYetValid.
            if now_unix_ms > 0 {
                prop_assert_eq!(
                    lease.verify(pinned, &world_id, now_unix_ms - 1),
                    Err(AdmissionLeaseError::NotYetValid)
                );
            }
        }
    }

    #[test]
    fn signed_admission_lease_rejects_wrong_source_wrong_world_and_tamper(
        world_id in arb_world_id(),
        other_world_id in arb_world_id(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        now_unix_ms in 10_u64..=10_000_000_000_u64,
        duration_ms in 1_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
        sig_flip_idx in any::<usize>(),
        sig_flip_mask in 1_u8..=u8::MAX,
    ) {
        let key_a = SigningKey::from_bytes(&secret_a);
        let key_b = SigningKey::from_bytes(&secret_b);
        let pinned_a = *key_a.verifying_key().as_bytes();
        let pinned_b = *key_b.verifying_key().as_bytes();

        let Some(lease) = SignedAdmissionLease::issue(&world_id, &key_a, now_unix_ms, duration_ms) else {
            return Err(TestCaseError::fail("expected valid lease"));
        };

        if pinned_a != pinned_b {
            prop_assert_eq!(
                lease.verify(pinned_b, &world_id, now_unix_ms),
                Err(AdmissionLeaseError::WrongSource)
            );
        }

        if world_id != other_world_id {
            prop_assert_eq!(
                lease.verify(pinned_a, &other_world_id, now_unix_ms),
                Err(AdmissionLeaseError::WrongWorld)
            );
        }

        // Unsupported version takes precedence.
        let mut bad_ver = lease.clone();
        bad_ver.lease.version = ADMISSION_LEASE_VERSION.wrapping_add(1);
        prop_assert_eq!(
            bad_ver.verify(pinned_a, &world_id, now_unix_ms),
            Err(AdmissionLeaseError::UnsupportedVersion)
        );

        // Single-bit signature tamper fails verification.
        let mut bad_sig = lease.clone();
        if !bad_sig.signature.is_empty() {
            let idx = sig_flip_idx % bad_sig.signature.len();
            bad_sig.signature[idx] ^= sig_flip_mask;
            prop_assert_eq!(
                bad_sig.verify(pinned_a, &world_id, now_unix_ms),
                Err(AdmissionLeaseError::BadSignature)
            );
        }

        // JSON round-trip preserves verifiability.
        let json = match serde_json::to_string(&lease) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("lease serialize failed: {err}"))),
        };
        let back: SignedAdmissionLease = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("lease deserialize failed: {err}"))),
        };
        prop_assert_eq!(&back, &lease);
        prop_assert_eq!(back.verify(pinned_a, &world_id, now_unix_ms), Ok(()));
    }

    #[test]
    fn admission_lease_error_resync_recoverability_partition(_dummy in 0_u8..1_u8) {
        prop_assert!(AdmissionLeaseError::Expired.is_resync_recoverable());
        prop_assert!(AdmissionLeaseError::NoLease.is_resync_recoverable());
        prop_assert!(AdmissionLeaseError::NotYetValid.is_resync_recoverable());

        prop_assert!(!AdmissionLeaseError::UnsupportedVersion.is_resync_recoverable());
        prop_assert!(!AdmissionLeaseError::WrongSource.is_resync_recoverable());
        prop_assert!(!AdmissionLeaseError::WrongWorld.is_resync_recoverable());
        prop_assert!(!AdmissionLeaseError::BadSignature.is_resync_recoverable());
        prop_assert!(!AdmissionLeaseError::ExcessiveDuration.is_resync_recoverable());
    }

    #[test]
    fn replica_admission_gate_existing_vs_new_spectator_and_lease_replacement(
        world_id in arb_world_id(),
        secret in any::<[u8; 32]>(),
        present in prop::collection::btree_set(1_u64..=64, 0..=16),
        candidate in 1_u64..=64,
        now_unix_ms in 100_u64..=10_000_000_000_u64,
        duration_ms in 10_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let pinned = *key.verifying_key().as_bytes();
        let Some(lease) = SignedAdmissionLease::issue(&world_id, &key, now_unix_ms, duration_ms) else {
            return Err(TestCaseError::fail("expected valid lease"));
        };

        let mut gate = ReplicaAdmissionGate::new(None, pinned, world_id.clone(), present.clone());
        prop_assert_eq!(gate.world_id(), world_id.as_str());
        prop_assert_eq!(gate.existing_count(), present.len());
        prop_assert!(!gate.has_lease());
        prop_assert_eq!(gate.remaining_ms(now_unix_ms), 0);

        let is_existing = present.contains(&candidate);
        prop_assert_eq!(gate.is_existing(candidate), is_existing);

        // Without a lease: existing participants pass, new spectators fail with NoLease.
        if is_existing {
            prop_assert_eq!(gate.admit(candidate, now_unix_ms), Ok(()));
        } else {
            prop_assert_eq!(
                gate.admit(candidate, now_unix_ms),
                Err(AdmissionLeaseError::NoLease)
            );
        }

        // Installing a valid lease admits new spectators inside window and refuses after expiry.
        gate.replace_lease(Some(lease.clone()));
        prop_assert!(gate.has_lease());
        prop_assert_eq!(gate.remaining_ms(now_unix_ms), duration_ms);
        prop_assert_eq!(gate.admit(candidate, now_unix_ms), Ok(()));

        let expired_ts = lease.lease.expires_at_unix_ms;
        if is_existing {
            prop_assert_eq!(gate.admit(candidate, expired_ts), Ok(()));
        } else {
            prop_assert_eq!(
                gate.admit(candidate, expired_ts),
                Err(AdmissionLeaseError::Expired)
            );
        }
    }

    #[test]
    fn durable_receiver_open_fresh_and_corrupt_journal_rejection(
        world_id in arb_world_id(),
        pinned in any::<[u8; 32]>(),
        garbage in prop::collection::vec(b'!'..=b'~', 1..=64)
            .prop_filter("non-json garbage", |b| !b.starts_with(b"{")),
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };

        // Fresh directory opens cleanly with no committed cursor.
        let receiver = match DurableReceiver::open(dir.path(), &world_id, pinned) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("fresh open failed: {err}"))),
        };
        prop_assert_eq!(receiver.committed_cursor(), None);
        prop_assert_eq!(receiver.header_version(), None);

        // Writing corrupt bytes to journal.jsonl makes open fail cleanly.
        let journal_path = dir.path().join(REPLICA_JOURNAL_FILE);
        if let Err(err) = fs::write(&journal_path, &garbage) {
            return Err(TestCaseError::fail(format!("write garbage failed: {err}")));
        }
        prop_assert!(DurableReceiver::open(dir.path(), &world_id, pinned).is_err());
    }
}
