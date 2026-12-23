//! Cross-module property-based integration tests for `world::replication` and
//! `world::admission_lease` (shared pinned writer key, domain separation,
//! policy-B spectator admission window, and fail-closed frame/lease isolation).
//!
//! Refs #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    ADMISSION_LEASE_DOMAIN, AdmissionLeaseError, JOURNAL_VERSION, JournalEntry,
    MAX_ADMISSION_LEASE_DURATION_MS, REPLICATION_DOMAIN, ReplicaAdmissionGate,
    ReplicationEnvelope, ReplicationError, ReplicationKind, ReplicationTracker,
    SESSION_NONCE_BYTES, SignedAdmissionLease, SignedReplicationEnvelope, frame_digest,
    journal_entry_line,
};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,16}"
}

fn build_snapshot_and_terminal(
    world_id: &str,
    writer: &SigningKey,
    session_nonce: [u8; SESSION_NONCE_BYTES],
    revoked_ids: &[u64],
) -> (Vec<u8>, Vec<u8>) {
    let source = *writer.verifying_key().as_bytes();
    let mut payload = journal_entry_line(&JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: JOURNAL_VERSION,
    });
    for &pid in revoked_ids {
        payload.extend_from_slice(&journal_entry_line(&JournalEntry::Revoked {
            participant_id: pid,
            by: None,
            revoked_at: None,
        }));
    }
    let snap_env = ReplicationEnvelope::snapshot(
        world_id,
        source,
        JOURNAL_VERSION,
        session_nonce,
        [0_u8; 32],
        payload,
    )
    .unwrap();
    let cursor_after = snap_env.cursor_after;
    let snap_bytes = SignedReplicationEnvelope::sign(snap_env, writer)
        .unwrap()
        .encode_frame()
        .unwrap();
    let term_env = ReplicationEnvelope::terminal(
        world_id,
        source,
        JOURNAL_VERSION,
        session_nonce,
        cursor_after,
        frame_digest(&snap_bytes),
    );
    let term_bytes = SignedReplicationEnvelope::sign(term_env, writer)
        .unwrap()
        .encode_frame()
        .unwrap();
    (snap_bytes, term_bytes)
}

proptest! {
    /// A single pinned writer key authenticates both the replication stream
    /// (`ReplicationTracker`) and the offline spectator `SignedAdmissionLease`
    /// (`ReplicaAdmissionGate`): existing participants at the verified cursor
    /// always pass regardless of lease expiry, whereas new spectators pass if
    /// and only if `issued_at <= now < expires_at`.
    #[test]
    fn shared_pinned_writer_sync_and_policy_b_admission_window(
        writer_bytes in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        revoked_ids in prop::collection::vec(1_u64..100, 0..4),
        present_ids in prop::collection::btree_set(1_u64..50, 1..6),
        new_spectator in 51_u64..200,
        issued_at in 1_000_000_u64..10_000_000_000,
        duration_ms in 1_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
        query_offset in 0_u64..10_000,
    ) {
        let writer = SigningKey::from_bytes(&writer_bytes);
        let pinned_source = *writer.verifying_key().as_bytes();

        let (snap_bytes, term_bytes) =
            build_snapshot_and_terminal(&world_id, &writer, nonce, &revoked_ids);
        let mut tracker =
            ReplicationTracker::new(&world_id, pinned_source, JOURNAL_VERSION, nonce).unwrap();
        let accepted_snap = tracker.accept(&snap_bytes).unwrap();
        prop_assert_eq!(accepted_snap.kind, ReplicationKind::Snapshot);
        prop_assert_eq!(accepted_snap.cursor_after.ordinal, u64::try_from(1 + revoked_ids.len()).unwrap());

        let accepted_term = tracker.accept(&term_bytes).unwrap();
        prop_assert_eq!(accepted_term.kind, ReplicationKind::Terminal);
        prop_assert_eq!(tracker.cursor(), accepted_snap.cursor_after);

        let lease = SignedAdmissionLease::issue(&world_id, &writer, issued_at, duration_ms).unwrap();
        let expires_at = issued_at + duration_ms;
        let gate = ReplicaAdmissionGate::new(
            Some(lease.clone()),
            pinned_source,
            world_id.clone(),
            present_ids.clone(),
        );

        // Existing participants at the verified cursor are never gated by lease window.
        for &existing in &present_ids {
            prop_assert!(gate.is_existing(existing));
            prop_assert_eq!(gate.admit(existing, issued_at.saturating_sub(1)), Ok(()));
            prop_assert_eq!(gate.admit(existing, issued_at), Ok(()));
            prop_assert_eq!(gate.admit(existing, expires_at.saturating_add(query_offset)), Ok(()));
        }

        // New spectators require `issued_at <= now < expires_at`.
        prop_assert!(!gate.is_existing(new_spectator));
        prop_assert_eq!(
            gate.admit(new_spectator, issued_at - 1),
            Err(AdmissionLeaseError::NotYetValid)
        );
        prop_assert_eq!(gate.admit(new_spectator, issued_at), Ok(()));
        prop_assert_eq!(gate.admit(new_spectator, expires_at - 1), Ok(()));
        prop_assert_eq!(
            gate.admit(new_spectator, expires_at.saturating_add(query_offset)),
            Err(AdmissionLeaseError::Expired)
        );

        // A gate with no lease admits existing participants and refuses new spectators.
        let no_lease_gate =
            ReplicaAdmissionGate::new(None, pinned_source, world_id, present_ids.clone());
        for &existing in &present_ids {
            prop_assert_eq!(no_lease_gate.admit(existing, issued_at), Ok(()));
        }
        prop_assert_eq!(
            no_lease_gate.admit(new_spectator, issued_at),
            Err(AdmissionLeaseError::NoLease)
        );
    }

    /// A foreign writer key is refused by both `ReplicationTracker::accept`
    /// (`UntrustedSource`, leaving cursor unchanged) and `ReplicaAdmissionGate::admit`
    /// (`WrongSource` for new spectators).
    #[test]
    fn foreign_writer_key_rejected_by_both_replication_and_admission_gate(
        pinned_bytes in any::<[u8; 32]>(),
        foreign_bytes in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        issued_at in 1_000_000_u64..10_000_000,
        duration_ms in 1_000_u64..86_400_000,
    ) {
        prop_assume!(pinned_bytes != foreign_bytes);
        let pinned = SigningKey::from_bytes(&pinned_bytes);
        let foreign = SigningKey::from_bytes(&foreign_bytes);
        let pinned_source = *pinned.verifying_key().as_bytes();

        let (foreign_snap, _) = build_snapshot_and_terminal(&world_id, &foreign, nonce, &[]);
        let mut tracker =
            ReplicationTracker::new(&world_id, pinned_source, JOURNAL_VERSION, nonce).unwrap();
        let cursor_before = tracker.cursor();
        prop_assert_eq!(
            tracker.accept(&foreign_snap),
            Err(ReplicationError::UntrustedSource)
        );
        prop_assert_eq!(tracker.cursor(), cursor_before);

        let foreign_lease =
            SignedAdmissionLease::issue(&world_id, &foreign, issued_at, duration_ms).unwrap();
        let gate = ReplicaAdmissionGate::new(
            Some(foreign_lease),
            pinned_source,
            world_id,
            BTreeSet::from([1_u64]),
        );
        prop_assert_eq!(gate.admit(1, issued_at), Ok(()));
        prop_assert_eq!(
            gate.admit(2, issued_at),
            Err(AdmissionLeaseError::WrongSource)
        );
    }

    /// Artifacts minted by the pinned writer for `world_b` are refused on
    /// `world_a` by both `ReplicationTracker` (`WorldMismatch`) and
    /// `ReplicaAdmissionGate` (`WrongWorld`).
    #[test]
    fn cross_world_isolation_across_replication_and_admission_lease(
        writer_bytes in any::<[u8; 32]>(),
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        issued_at in 1_000_000_u64..10_000_000,
        duration_ms in 1_000_u64..86_400_000,
    ) {
        prop_assume!(world_a != world_b);
        let writer = SigningKey::from_bytes(&writer_bytes);
        let pinned_source = *writer.verifying_key().as_bytes();

        let (world_b_snap, _) = build_snapshot_and_terminal(&world_b, &writer, nonce, &[]);
        let mut tracker =
            ReplicationTracker::new(&world_a, pinned_source, JOURNAL_VERSION, nonce).unwrap();
        prop_assert_eq!(
            tracker.accept(&world_b_snap),
            Err(ReplicationError::WorldMismatch)
        );

        let world_b_lease =
            SignedAdmissionLease::issue(&world_b, &writer, issued_at, duration_ms).unwrap();
        let gate = ReplicaAdmissionGate::new(
            Some(world_b_lease),
            pinned_source,
            world_a,
            BTreeSet::new(),
        );
        prop_assert_eq!(
            gate.admit(42, issued_at),
            Err(AdmissionLeaseError::WrongWorld)
        );
    }

    /// Replication and admission-lease signing domains are strictly disjoint,
    /// and flipping any bit of either signature (or extending lease expiry
    /// post-signing) fails closed with `BadSignature`.
    #[test]
    fn domain_separation_and_signature_tamper_resistance(
        writer_bytes in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        issued_at in 1_000_000_u64..10_000_000,
        duration_ms in 1_000_u64..86_400_000,
        bit_index in 0_usize..512,
    ) {
        prop_assert_ne!(REPLICATION_DOMAIN, ADMISSION_LEASE_DOMAIN);

        let writer = SigningKey::from_bytes(&writer_bytes);
        let pinned_source = *writer.verifying_key().as_bytes();

        // Tamper with replication frame signature.
        let (snap_bytes, _) = build_snapshot_and_terminal(&world_id, &writer, nonce, &[]);
        let mut decoded = SignedReplicationEnvelope::decode_frame(&snap_bytes).unwrap();
        decoded.signature[bit_index / 8] ^= 1_u8 << (bit_index % 8);
        let tampered_frame = decoded.encode_frame().unwrap();
        let mut tracker =
            ReplicationTracker::new(&world_id, pinned_source, JOURNAL_VERSION, nonce).unwrap();
        prop_assert_eq!(
            tracker.accept(&tampered_frame),
            Err(ReplicationError::BadSignature)
        );

        // Tamper with admission lease signature and expiry.
        let mut lease =
            SignedAdmissionLease::issue(&world_id, &writer, issued_at, duration_ms).unwrap();
        let mut bad_sig_lease = lease.clone();
        bad_sig_lease.signature[bit_index / 8] ^= 1_u8 << (bit_index % 8);
        prop_assert_eq!(
            bad_sig_lease.verify(pinned_source, &world_id, issued_at),
            Err(AdmissionLeaseError::BadSignature)
        );

        lease.lease.expires_at_unix_ms = lease.lease.expires_at_unix_ms.saturating_add(1);
        prop_assert_eq!(
            lease.verify(pinned_source, &world_id, issued_at),
            Err(AdmissionLeaseError::BadSignature)
        );
    }

    /// Out-of-bounds admission lease durations never mint, and replication
    /// frames captured under one session nonce are refused when replayed into
    /// a different session without mutating tracker state.
    #[test]
    fn lease_duration_bounds_and_session_nonce_replay_isolation(
        writer_bytes in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        nonce_a in any::<[u8; SESSION_NONCE_BYTES]>(),
        nonce_b in any::<[u8; SESSION_NONCE_BYTES]>(),
        issued_at in 1_000_000_u64..10_000_000,
        excess_ms in 1_u64..1_000_000,
    ) {
        prop_assume!(nonce_a != nonce_b);
        let writer = SigningKey::from_bytes(&writer_bytes);
        let pinned_source = *writer.verifying_key().as_bytes();

        prop_assert!(SignedAdmissionLease::issue(&world_id, &writer, issued_at, 0).is_none());
        prop_assert!(
            SignedAdmissionLease::issue(
                &world_id,
                &writer,
                issued_at,
                MAX_ADMISSION_LEASE_DURATION_MS + excess_ms,
            )
            .is_none()
        );
        prop_assert!(
            SignedAdmissionLease::issue(&world_id, &writer, u64::MAX, 1).is_none()
        );

        let (snap_a, _) = build_snapshot_and_terminal(&world_id, &writer, nonce_a, &[]);
        let mut tracker_b =
            ReplicationTracker::new(&world_id, pinned_source, JOURNAL_VERSION, nonce_b).unwrap();
        let before = tracker_b.cursor();
        prop_assert_eq!(
            tracker_b.accept(&snap_a),
            Err(ReplicationError::NonceMismatch)
        );
        prop_assert_eq!(tracker_b.cursor(), before);
    }
}
