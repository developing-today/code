//! Property-based tests for `id_worlds::world` program-upgrade snapshot codec,
//! probe-then-commit migration semantics, and bit-for-bit rollback guarantees.

use id_worlds::world::{
    MAX_PROGRAM_STATE_BYTES, ProgramSnapshot, RunningProgram, SNAPSHOT_FORMAT_CURRENT,
    SNAPSHOT_FORMAT_V1, UpgradeOutcome, upgrade_program,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn snapshot_v1_and_v2_encode_decode_roundtrip_and_checksum_tamper(
        state in prop::collection::vec(any::<u8>(), 0..512),
        bad_version in (3_u16..1000_u16),
        flip_offset in any::<usize>(),
        flip_bit in 0_u8..8_u8,
    ) {
        // Legacy v1 round-trip.
        let v1 = ProgramSnapshot {
            format_version: SNAPSHOT_FORMAT_V1,
            state: state.clone(),
        };
        let v1_wire_res = v1.encode();
        prop_assert!(v1_wire_res.is_ok());
        if let Ok(v1_wire) = v1_wire_res {
            let v1_decoded = ProgramSnapshot::decode(&v1_wire);
            prop_assert!(v1_decoded.is_ok());
            if let Ok(decoded) = v1_decoded {
                prop_assert_eq!(decoded, v1);
            }
        }

        // Current v2 round-trip.
        let v2 = ProgramSnapshot::new(state);
        let v2_wire_res = v2.encode();
        prop_assert!(v2_wire_res.is_ok());
        if let Ok(mut v2_wire) = v2_wire_res {
            let v2_decoded = ProgramSnapshot::decode(&v2_wire);
            prop_assert!(v2_decoded.is_ok());
            if let Ok(decoded) = v2_decoded {
                prop_assert_eq!(decoded, v2);
            }

            // Flipping any single bit anywhere in the v2 wire bytes must fail decode.
            let idx = flip_offset % v2_wire.len();
            v2_wire[idx] ^= 1_u8 << flip_bit;
            prop_assert!(ProgramSnapshot::decode(&v2_wire).is_err());
        }

        // Unsupported format version fails on encode.
        let invalid = ProgramSnapshot {
            format_version: bad_version,
            state: Vec::new(),
        };
        prop_assert!(invalid.encode().is_err());
    }

    #[test]
    fn upgrade_program_migrates_or_carries_unchanged_and_refreshes_v1_envelope(
        initial_state in prop::collection::vec(any::<u8>(), 0..256),
        from_version in 1_u32..500_u32,
        target_version in 1_u32..500_u32,
        use_v1_input in any::<bool>(),
        use_migrate in any::<bool>(),
        suffix_byte in any::<u8>(),
    ) {
        let initial_snap = ProgramSnapshot {
            format_version: if use_v1_input {
                SNAPSHOT_FORMAT_V1
            } else {
                SNAPSHOT_FORMAT_CURRENT
            },
            state: initial_state.clone(),
        };
        let wire_res = initial_snap.encode();
        prop_assert!(wire_res.is_ok());
        if let Ok(wire) = wire_res {
            let mut program = RunningProgram {
                version: from_version,
                snapshot: wire,
            };

            let migrate_fn = |bytes: &[u8], old_v: u32, new_v: u32| -> anyhow::Result<Vec<u8>> {
                let mut out = bytes.to_vec();
                out.extend_from_slice(&old_v.to_le_bytes());
                out.extend_from_slice(&new_v.to_le_bytes());
                out.push(suffix_byte);
                Ok(out)
            };

            let outcome_res = if use_migrate {
                upgrade_program(&mut program, target_version, Some(&migrate_fn))
            } else {
                upgrade_program(&mut program, target_version, None)
            };
            prop_assert!(outcome_res.is_ok());
            if let Ok(outcome) = outcome_res {
                prop_assert_eq!(program.version, target_version);
                let decoded_res = ProgramSnapshot::decode(&program.snapshot);
                prop_assert!(decoded_res.is_ok());
                if let Ok(decoded) = decoded_res {
                    prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
                    if use_migrate && target_version != from_version {
                        prop_assert_eq!(outcome, UpgradeOutcome::Migrated);
                        let mut expected = initial_state;
                        expected.extend_from_slice(&from_version.to_le_bytes());
                        expected.extend_from_slice(&target_version.to_le_bytes());
                        expected.push(suffix_byte);
                        prop_assert_eq!(decoded.state, expected);
                    } else {
                        prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
                        prop_assert_eq!(decoded.state, initial_state);
                    }
                }
            }
        }
    }

    #[test]
    fn upgrade_program_rolls_back_bit_for_bit_on_failure(
        initial_state in prop::collection::vec(any::<u8>(), 0..128),
        from_version in 1_u32..500_u32,
        delta in 1_u32..50_u32,
    ) {
        let target_version = from_version.saturating_add(delta);
        prop_assume!(target_version != from_version);
        let wire_res = ProgramSnapshot::new(initial_state).encode();
        prop_assert!(wire_res.is_ok());
        if let Ok(wire) = wire_res {
            let original = RunningProgram {
                version: from_version,
                snapshot: wire,
            };

            // Failing guest migrate leaves program bit-for-bit unchanged.
            let mut prog_err = original.clone();
            let failing_migrate = |_bytes: &[u8], _old_v: u32, _new_v: u32| -> anyhow::Result<Vec<u8>> {
                anyhow::bail!("simulated migration refusal")
            };
            prop_assert!(upgrade_program(&mut prog_err, target_version, Some(&failing_migrate)).is_err());
            prop_assert_eq!(&prog_err, &original);

            // Oversized migrated output rolls back bit-for-bit without truncating.
            let mut prog_big = original.clone();
            let oversized_migrate = |_bytes: &[u8], _old_v: u32, _new_v: u32| -> anyhow::Result<Vec<u8>> {
                Ok(vec![0_u8; MAX_PROGRAM_STATE_BYTES.saturating_add(1)])
            };
            prop_assert!(upgrade_program(&mut prog_big, target_version, Some(&oversized_migrate)).is_err());
            prop_assert_eq!(&prog_big, &original);
        }
    }
}
