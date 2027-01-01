//! Property-based edge-case tests for `id_worlds::world::upgrade`
//! snapshot envelope round-trips, corruption detection, and atomic rollback.

use id_worlds::world::{
    ProgramSnapshot, RunningProgram, SNAPSHOT_FORMAT_CURRENT, SNAPSHOT_FORMAT_V1, SNAPSHOT_MAGIC,
    UpgradeOutcome, upgrade_program,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn snapshot_v2_and_v1_encode_decode_round_trip(
        state in prop::collection::vec(any::<u8>(), 0..512),
        bad_version in 3u16..=u16::MAX,
    ) {
        let v2 = ProgramSnapshot::new(state.clone());
        prop_assert_eq!(v2.format_version, SNAPSHOT_FORMAT_CURRENT);
        let wire_v2 = v2.encode();
        prop_assert!(wire_v2.is_ok());
        if let Ok(bytes) = wire_v2 {
            prop_assert_eq!(bytes.len(), 14 + state.len());
            prop_assert!(bytes.starts_with(&SNAPSHOT_MAGIC));
            let decoded = ProgramSnapshot::decode(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(round_tripped) = decoded {
                prop_assert_eq!(round_tripped, v2);
            }
        }

        let v1 = ProgramSnapshot {
            format_version: SNAPSHOT_FORMAT_V1,
            state: state.clone(),
        };
        let wire_v1 = v1.encode();
        prop_assert!(wire_v1.is_ok());
        if let Ok(bytes) = wire_v1 {
            prop_assert_eq!(bytes.len(), 5 + state.len());
            prop_assert!(bytes.starts_with(&SNAPSHOT_MAGIC));
            let decoded = ProgramSnapshot::decode(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(round_tripped) = decoded {
                prop_assert_eq!(round_tripped, v1);
            }
        }

        let unsupported = ProgramSnapshot {
            format_version: bad_version,
            state,
        };
        prop_assert!(unsupported.encode().is_err());
    }

    #[test]
    fn snapshot_v2_detects_single_byte_corruption_and_truncation(
        state in prop::collection::vec(any::<u8>(), 1..256),
        corrupt_pick in any::<usize>(),
        trunc_pick in 1usize..=270usize,
    ) {
        let snap = ProgramSnapshot::new(state);
        let wire = snap.encode();
        prop_assert!(wire.is_ok());
        if let Ok(bytes) = wire {
            let mut corrupted = bytes.clone();
            let idx = corrupt_pick % corrupted.len();
            if let Some(slot) = corrupted.get_mut(idx) {
                *slot ^= 0x01;
            }
            // Note: flipping byte 4 from 2 -> 3 fails unsupported version;
            // flipping byte 4 from 2 -> 1 would reinterpret as legacy v1,
            // which XOR with 0x01 cannot trigger because 2 ^ 1 == 3.
            prop_assert!(ProgramSnapshot::decode(&corrupted).is_err());

            let cut = trunc_pick % bytes.len();
            let truncated = bytes.get(..cut).unwrap_or(&[]);
            prop_assert!(ProgramSnapshot::decode(truncated).is_err());
        }
    }

    #[test]
    fn upgrade_program_commits_migrated_or_carried_unchanged(
        state in prop::collection::vec(any::<u8>(), 0..256),
        from_version in 0u32..10_000u32,
        delta in 1u32..10_000u32,
        tag in any::<u8>(),
        start_v1 in any::<bool>(),
    ) {
        let target_version = from_version.wrapping_add(delta);
        let initial_snap = if start_v1 {
            ProgramSnapshot {
                format_version: SNAPSHOT_FORMAT_V1,
                state: state.clone(),
            }
        } else {
            ProgramSnapshot::new(state.clone())
        };
        let initial_wire = initial_snap.encode();
        prop_assert!(initial_wire.is_ok());
        if let Ok(wire) = initial_wire {
            // 1. Upgrade with migrate closure
            let mut prog_migrated = RunningProgram {
                version: from_version,
                snapshot: wire.clone(),
            };
            let migrate_fn = |old: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
                let mut next = Vec::with_capacity(old.len() + 1);
                next.extend_from_slice(old);
                next.push(tag);
                Ok(next)
            };
            let res = upgrade_program(&mut prog_migrated, target_version, Some(&migrate_fn));
            prop_assert!(res.is_ok());
            if let Ok(outcome) = res {
                prop_assert_eq!(outcome, UpgradeOutcome::Migrated);
            }
            prop_assert_eq!(prog_migrated.version, target_version);
            let decoded = ProgramSnapshot::decode(&prog_migrated.snapshot);
            prop_assert!(decoded.is_ok());
            if let Ok(snap) = decoded {
                prop_assert_eq!(snap.format_version, SNAPSHOT_FORMAT_CURRENT);
                let mut expected = state.clone();
                expected.push(tag);
                prop_assert_eq!(snap.state, expected);
            }

            // 2. Upgrade without migrate closure carries state byte-for-byte
            let mut prog_carried = RunningProgram {
                version: from_version,
                snapshot: wire.clone(),
            };
            let res_carry = upgrade_program(&mut prog_carried, target_version, None);
            prop_assert!(res_carry.is_ok());
            if let Ok(outcome) = res_carry {
                prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
            }
            prop_assert_eq!(prog_carried.version, target_version);
            let decoded_carry = ProgramSnapshot::decode(&prog_carried.snapshot);
            prop_assert!(decoded_carry.is_ok());
            if let Ok(snap) = decoded_carry {
                prop_assert_eq!(snap.format_version, SNAPSHOT_FORMAT_CURRENT);
                prop_assert_eq!(snap.state, state.clone());
            }

            // 3. Same-version upgrade skips migrate closure even if it would fail
            let mut prog_same = RunningProgram {
                version: from_version,
                snapshot: wire,
            };
            let fail_fn = |_old: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
                anyhow::bail!("must not run on same-version upgrade")
            };
            let res_same = upgrade_program(&mut prog_same, from_version, Some(&fail_fn));
            prop_assert!(res_same.is_ok());
            if let Ok(outcome) = res_same {
                prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
            }
            prop_assert_eq!(prog_same.version, from_version);
        }
    }

    #[test]
    fn upgrade_program_rolls_back_atomically_on_failure(
        state in prop::collection::vec(any::<u8>(), 0..256),
        from_version in 0u32..10_000u32,
        delta in 1u32..10_000u32,
    ) {
        let target_version = from_version.wrapping_add(delta);
        let wire = ProgramSnapshot::new(state).encode();
        prop_assert!(wire.is_ok());
        if let Ok(bytes) = wire {
            let mut prog = RunningProgram {
                version: from_version,
                snapshot: bytes.clone(),
            };
            let fail_migrate = |_old: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
                anyhow::bail!("simulated migration refusal")
            };
            let res = upgrade_program(&mut prog, target_version, Some(&fail_migrate));
            prop_assert!(res.is_err());
            prop_assert_eq!(prog.version, from_version);
            prop_assert_eq!(prog.snapshot, bytes);
        }

        // Corrupted initial snapshot also fails without mutating version or bytes
        let bad_bytes = vec![0x00, 0x01, 0x02, 0x03, 0x04];
        let mut bad_prog = RunningProgram {
            version: from_version,
            snapshot: bad_bytes.clone(),
        };
        let res_bad = upgrade_program(&mut bad_prog, target_version, None);
        prop_assert!(res_bad.is_err());
        prop_assert_eq!(bad_prog.version, from_version);
        prop_assert_eq!(bad_prog.snapshot, bad_bytes);
    }
}
