//! Property-based integration invariants for `id_worlds::world::upgrade`.
//!
//! Verifies `ProgramSnapshot` v1 and v2 wire round-trips, magic/checksum/
//! truncation tamper rejection, `upgrade_program` `Migrated` and
//! `CarriedUnchanged` outcomes (including v1-to-v2 envelope refresh), and
//! bit-for-bit rollback when migration fails or the live snapshot is corrupt.

use id_worlds::world::{
    ProgramSnapshot, RunningProgram, SNAPSHOT_FORMAT_CURRENT, SNAPSHOT_FORMAT_V1, SNAPSHOT_MAGIC,
    UpgradeOutcome, upgrade_program,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_snapshot_v1_and_v2_encode_decode_roundtrip(
        state in proptest::collection::vec(any::<u8>(), 0..=1024),
    ) {
        let v2 = ProgramSnapshot::new(state.clone());
        prop_assert_eq!(v2.format_version, SNAPSHOT_FORMAT_CURRENT);
        let Ok(v2_wire) = v2.encode() else {
            return Err(TestCaseError::fail("v2 encode failed"));
        };
        prop_assert_eq!(v2_wire.len(), 14 + state.len());
        prop_assert_eq!(&v2_wire[..4], &SNAPSHOT_MAGIC);
        let Ok(v2_decoded) = ProgramSnapshot::decode(&v2_wire) else {
            return Err(TestCaseError::fail("v2 decode failed"));
        };
        prop_assert_eq!(v2_decoded, v2);

        let v1 = ProgramSnapshot {
            format_version: SNAPSHOT_FORMAT_V1,
            state: state.clone(),
        };
        let Ok(v1_wire) = v1.encode() else {
            return Err(TestCaseError::fail("v1 encode failed"));
        };
        prop_assert_eq!(v1_wire.len(), 5 + state.len());
        let Ok(v1_decoded) = ProgramSnapshot::decode(&v1_wire) else {
            return Err(TestCaseError::fail("v1 decode failed"));
        };
        prop_assert_eq!(v1_decoded, v1);
    }

    #[test]
    fn prop_snapshot_v2_rejects_any_single_byte_flip_or_truncation(
        state in proptest::collection::vec(any::<u8>(), 1..=512),
        flip_pos_seed in any::<usize>(),
        flip_mask in 1u8..=255u8,
    ) {
        let snap = ProgramSnapshot::new(state);
        let Ok(wire) = snap.encode() else {
            return Err(TestCaseError::fail("v2 encode failed"));
        };

        let flip_idx = flip_pos_seed % wire.len();
        let mut flipped = wire.clone();
        flipped[flip_idx] ^= flip_mask;
        // Byte 4 flipped to 1 would reinterpret the payload as v1; exclude that single case.
        if !(flip_idx == 4 && flipped[4] == 1) {
            prop_assert!(ProgramSnapshot::decode(&flipped).is_err());
        }

        let truncated = &wire[..wire.len() - 1];
        prop_assert!(ProgramSnapshot::decode(truncated).is_err());

        let mut extended = wire;
        extended.push(0);
        prop_assert!(ProgramSnapshot::decode(&extended).is_err());
    }

    #[test]
    fn prop_upgrade_program_commits_migrated_or_carried_state_at_current_format(
        initial_state in proptest::collection::vec(any::<u8>(), 0..=256),
        migrated_suffix in proptest::collection::vec(any::<u8>(), 0..=64),
        from_ver in 1u32..=100u32,
        delta in 0u32..=10u32,
        start_v1 in any::<bool>(),
        has_migrate in any::<bool>(),
    ) {
        let to_ver = from_ver.saturating_add(delta);
        let initial_snap = ProgramSnapshot {
            format_version: if start_v1 {
                SNAPSHOT_FORMAT_V1
            } else {
                SNAPSHOT_FORMAT_CURRENT
            },
            state: initial_state.clone(),
        };
        let Ok(wire) = initial_snap.encode() else {
            return Err(TestCaseError::fail("initial snapshot encode failed"));
        };
        let mut program = RunningProgram {
            version: from_ver,
            snapshot: wire,
        };

        let suffix_for_cb = migrated_suffix.clone();
        let migrate_fn = move |old: &[u8], old_v: u32, new_v: u32| -> anyhow::Result<Vec<u8>> {
            anyhow::ensure!(old_v == from_ver && new_v == to_ver);
            let mut next = old.to_vec();
            next.extend_from_slice(&suffix_for_cb);
            Ok(next)
        };

        let outcome = if has_migrate {
            upgrade_program(&mut program, to_ver, Some(&migrate_fn))
        } else {
            upgrade_program(&mut program, to_ver, None)
        };
        let Ok(outcome) = outcome else {
            return Err(TestCaseError::fail("upgrade_program unexpectedly failed"));
        };

        prop_assert_eq!(program.version, to_ver);
        let Ok(decoded) = ProgramSnapshot::decode(&program.snapshot) else {
            return Err(TestCaseError::fail("committed snapshot did not decode"));
        };
        prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);

        if to_ver == from_ver || !has_migrate {
            prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
            prop_assert_eq!(decoded.state, initial_state);
        } else {
            prop_assert_eq!(outcome, UpgradeOutcome::Migrated);
            let mut expected = initial_state;
            expected.extend_from_slice(&migrated_suffix);
            prop_assert_eq!(decoded.state, expected);
        }
    }

    #[test]
    fn prop_upgrade_program_rolls_back_bit_for_bit_on_failure(
        initial_state in proptest::collection::vec(any::<u8>(), 0..=256),
        from_ver in 1u32..=50u32,
        step in 1u32..=10u32,
        corrupt_wire in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let to_ver = from_ver.saturating_add(step);
        let Ok(valid_wire) = ProgramSnapshot::new(initial_state).encode() else {
            return Err(TestCaseError::fail("encode failed"));
        };
        let mut program = RunningProgram {
            version: from_ver,
            snapshot: valid_wire.clone(),
        };
        let failing_migrate = |_old: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
            anyhow::bail!("simulated guest migration refusal")
        };

        let res = upgrade_program(&mut program, to_ver, Some(&failing_migrate));
        prop_assert!(res.is_err());
        prop_assert_eq!(program.version, from_ver);
        prop_assert_eq!(program.snapshot, valid_wire);

        // Corrupt live snapshot must also fail without mutating the running program.
        if corrupt_wire.len() < 5 || corrupt_wire[..4] != SNAPSHOT_MAGIC {
            let mut bad_prog = RunningProgram {
                version: from_ver,
                snapshot: corrupt_wire.clone(),
            };
            prop_assert!(upgrade_program(&mut bad_prog, to_ver, None).is_err());
            prop_assert_eq!(bad_prog.version, from_ver);
            prop_assert_eq!(bad_prog.snapshot, corrupt_wire);
        }
    }
}
