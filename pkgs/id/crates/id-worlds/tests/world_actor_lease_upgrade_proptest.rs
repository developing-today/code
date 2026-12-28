//! Property-based invariants for `id_worlds::world` write-lease transitions
//! and carried-state program upgrades (Wave 29, `20261225-041616`).
//!
//! Audited submodules:
//! - `pkgs/id/crates/id-worlds/src/world/actor/lease.rs`
//! - `pkgs/id/crates/id-worlds/src/world/actor/upgrade.rs`
//!
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::world::{
    DO_WRITE_LEASE_HOLDER, ProgramSnapshot, RunningProgram, SNAPSHOT_MAGIC, UpgradeOutcome,
    WorldCore, WorldHandle, WorldLimits, WriteLease, upgrade_program,
};
use proptest::prelude::*;

fn holder_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,18}".prop_filter("must not collide with DO holder", |h| {
        h != DO_WRITE_LEASE_HOLDER
    })
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn write_lease_grant_renew_handoff_revoke_validates_history(
        native_holder in holder_strategy(),
        term_ms in 1_000_u64..120_000,
        renew_delta in 1_000_u64..120_000,
        base_pos in 1_u64..1_000,
    ) {
        let mut lease = WriteLease::bootstrap();
        prop_assert!(lease.is_bootstrap());
        prop_assert_eq!(lease.holder.as_deref(), Some(DO_WRITE_LEASE_HOLDER));
        prop_assert!(lease.validate_history().is_ok());

        let t1 = term_ms;
        let t2 = t1.saturating_add(renew_delta);
        prop_assert!(lease.apply_handoff(DO_WRITE_LEASE_HOLDER, &native_holder, 1, Some(t1), base_pos).is_ok());
        prop_assert_eq!(lease.holder.as_deref(), Some(native_holder.as_str()));
        prop_assert_eq!(lease.epoch, 1);
        prop_assert!(!lease.is_expired(t1.saturating_sub(1)));
        prop_assert!(lease.is_expired(t1));

        prop_assert!(lease.apply_renew(&native_holder, 1, t2, base_pos.saturating_add(1)).is_ok());
        prop_assert_eq!(lease.expires_at_ms, Some(t2));
        prop_assert!(lease.check_writer(&native_holder, 1, t1).is_ok());

        prop_assert!(lease.apply_revoke(&native_holder, 2, "expired-recovery", base_pos.saturating_add(2)).is_ok());
        prop_assert!(lease.holder.is_none());
        prop_assert_eq!(lease.epoch, 2);

        prop_assert!(lease.apply_grant(DO_WRITE_LEASE_HOLDER, 3, None, base_pos.saturating_add(3)).is_ok());
        prop_assert_eq!(lease.holder.as_deref(), Some(DO_WRITE_LEASE_HOLDER));
        prop_assert_eq!(lease.epoch, 3);
        prop_assert!(lease.validate_history().is_ok());
    }

    #[test]
    fn write_lease_check_writer_rejects_wrong_holder_stale_epoch_and_expiry(
        native_holder in holder_strategy(),
        impostor in holder_strategy(),
        expiry in 500_u64..50_000,
    ) {
        prop_assume!(native_holder != impostor);
        let mut lease = WriteLease::bootstrap();
        // A handoff advances the epoch by exactly one from the bootstrap
        // epoch 0, so the native holder takes over at epoch 1.
        prop_assert!(lease.apply_handoff(DO_WRITE_LEASE_HOLDER, &native_holder, 1, Some(expiry), 10).is_ok());

        prop_assert!(lease.check_writer(&native_holder, 1, expiry.saturating_sub(1)).is_ok());
        prop_assert!(lease.check_writer(&impostor, 1, expiry.saturating_sub(1)).is_err());
        prop_assert!(lease.check_writer(&native_holder, 0, expiry.saturating_sub(1)).is_err());
        prop_assert!(lease.check_writer(&native_holder, 2, expiry.saturating_sub(1)).is_err());
        prop_assert!(lease.check_writer(&native_holder, 1, expiry).is_err());
        prop_assert!(lease.check_writer(&native_holder, 1, expiry.saturating_add(1)).is_err());
    }

    #[test]
    fn program_snapshot_encode_decode_roundtrips_and_rejects_bad_magic(
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        bad_byte in 1_u8..=255,
    ) {
        let encoded_res = ProgramSnapshot::new(payload.clone()).encode();
        prop_assert!(encoded_res.is_ok());
        if let Ok(mut encoded) = encoded_res {
            prop_assert!(encoded.len() >= SNAPSHOT_MAGIC.len());
            prop_assert_eq!(&encoded[..4], &SNAPSHOT_MAGIC);

            let decoded = ProgramSnapshot::decode(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(snap) = decoded {
                prop_assert_eq!(snap.state, payload);
            }

            encoded[0] ^= bad_byte;
            prop_assert!(ProgramSnapshot::decode(&encoded).is_err());
        }
    }

    #[test]
    fn upgrade_program_same_version_carries_state_unchanged(
        version in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let encoded_res = ProgramSnapshot::new(payload.clone()).encode();
        prop_assert!(encoded_res.is_ok());
        if let Ok(encoded) = encoded_res {
            let mut running = RunningProgram {
                version,
                snapshot: encoded,
            };
            let outcome = upgrade_program(&mut running, version, None);
            prop_assert!(outcome.is_ok());
            if let Ok(kind) = outcome {
                prop_assert_eq!(kind, UpgradeOutcome::CarriedUnchanged);
            }
            prop_assert_eq!(running.version, version);
            let decoded = ProgramSnapshot::decode(&running.snapshot);
            prop_assert!(decoded.is_ok());
            if let Ok(snap) = decoded {
                prop_assert_eq!(snap.state, payload);
            }
        }
    }

    #[test]
    fn world_handle_without_journal_refuses_handoff_write_lease(
        world_id in world_id_strategy(),
        target_holder in holder_strategy(),
        epoch in 1_u64..100,
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread().enable_all().build();
        prop_assert!(rt_res.is_ok());
        if let Ok(rt) = rt_res {
            let refused: Result<bool, String> = rt.block_on(async move {
                let core = WorldCore::new(&world_id, WorldLimits::default())
                    .map_err(|e| format!("WorldCore::new failed: {e}"))?;
                let handle = WorldHandle::spawn(core);
                let res = handle
                    .handoff_write_lease(target_holder, epoch, Some(u64::MAX))
                    .await;
                let _ = handle.shutdown().await;
                Ok(res.is_err())
            });
            prop_assert_eq!(refused, Ok(true));
        }
    }
}
