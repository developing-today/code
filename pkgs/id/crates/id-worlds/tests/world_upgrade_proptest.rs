//! Property-based tests for `id_worlds::world` program upgrade and versioned
//! snapshot envelope invariants (`src/world/upgrade.rs`, F12.9, #1066, Refs #20785).

use anyhow::bail;
use id_worlds::world::{
    MAX_PROGRAM_STATE_BYTES, ProgramSnapshot, RunningProgram, SNAPSHOT_FORMAT_CURRENT,
    SNAPSHOT_FORMAT_V1, SNAPSHOT_MAGIC, UpgradeOutcome, upgrade_program,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Current-format (v2) snapshots encode to `14 + state.len()` bytes with the
    /// expected header and round-trip losslessly through `decode`.
    #[test]
    fn v2_snapshot_encode_decode_roundtrip(
        state in prop::collection::vec(any::<u8>(), 0..=4096),
    ) {
        let snapshot = ProgramSnapshot::new(state.clone());
        let Ok(wire) = snapshot.encode() else {
            return Err(TestCaseError::fail("v2 encode failed for bounded state"));
        };
        prop_assert_eq!(wire.len(), 14 + state.len());
        prop_assert_eq!(&wire[..4], &SNAPSHOT_MAGIC);
        prop_assert_eq!(&wire[4..6], &SNAPSHOT_FORMAT_CURRENT.to_le_bytes());

        let Ok(decoded) = ProgramSnapshot::decode(&wire) else {
            return Err(TestCaseError::fail("v2 decode failed on freshly encoded bytes"));
        };
        prop_assert_eq!(decoded.clone(), snapshot);
        prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
        prop_assert_eq!(decoded.state, state);
    }

    /// Legacy v1 snapshots encode to `5 + state.len()` bytes and decode back
    /// preserving `SNAPSHOT_FORMAT_V1` and exact state bytes.
    #[test]
    fn v1_snapshot_encode_decode_roundtrip(
        state in prop::collection::vec(any::<u8>(), 0..=4096),
    ) {
        let snapshot = ProgramSnapshot {
            format_version: SNAPSHOT_FORMAT_V1,
            state: state.clone(),
        };
        let Ok(wire) = snapshot.encode() else {
            return Err(TestCaseError::fail("v1 encode failed for bounded state"));
        };
        prop_assert_eq!(wire.len(), 5 + state.len());
        prop_assert_eq!(&wire[..4], &SNAPSHOT_MAGIC);
        prop_assert_eq!(wire[4], 1);

        let Ok(decoded) = ProgramSnapshot::decode(&wire) else {
            return Err(TestCaseError::fail("v1 decode failed on freshly encoded bytes"));
        };
        prop_assert_eq!(decoded.clone(), snapshot);
        prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_V1);
        prop_assert_eq!(decoded.state, state);
    }

    /// Any single-byte corruption of a v2 snapshot (magic, version high byte,
    /// length header, state byte, or FNV-1a checksum) is rejected by `decode`,
    /// except the intentional legacy-dispatch case where byte 4 is flipped to `1`.
    #[test]
    fn v2_snapshot_single_byte_flip_rejected(
        state in prop::collection::vec(any::<u8>(), 0..=1024),
        flip_seed in any::<usize>(),
        xor_mask in 1_u8..=u8::MAX,
    ) {
        let snapshot = ProgramSnapshot::new(state);
        let Ok(mut wire) = snapshot.encode() else {
            return Err(TestCaseError::fail("v2 encode failed"));
        };
        let idx = flip_seed % wire.len();
        prop_assume!(!(idx == 4 && (wire[4] ^ xor_mask) == 1));
        wire[idx] ^= xor_mask;
        prop_assert!(ProgramSnapshot::decode(&wire).is_err());
    }

    /// Truncating or appending trailing bytes to a v2 snapshot is always rejected.
    #[test]
    fn v2_snapshot_truncation_or_trailing_bytes_rejected(
        state in prop::collection::vec(any::<u8>(), 0..=512),
        cut in 1_usize..=14,
        extra in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let Ok(wire) = ProgramSnapshot::new(state).encode() else {
            return Err(TestCaseError::fail("v2 encode failed"));
        };
        let trunc_len = wire.len().saturating_sub(cut);
        prop_assert!(ProgramSnapshot::decode(&wire[..trunc_len]).is_err());

        let mut extended = wire;
        extended.extend_from_slice(&extra);
        prop_assert!(ProgramSnapshot::decode(&extended).is_err());
    }

    /// Bad magic headers and unsupported format versions are refused by both
    /// `encode` and `decode`.
    #[test]
    fn bad_magic_and_unsupported_versions_rejected(
        bad_magic in any::<[u8; 4]>().prop_filter("must differ from IDWS", |m| *m != SNAPSHOT_MAGIC),
        tail in prop::collection::vec(any::<u8>(), 0..=64),
        bad_version in (3_u16..=u16::MAX).prop_filter("low byte != 1", |v| (v & 0xff) != 1),
    ) {
        let mut bad_wire = Vec::with_capacity(4 + tail.len());
        bad_wire.extend_from_slice(&bad_magic);
        bad_wire.extend_from_slice(&tail);
        prop_assert!(ProgramSnapshot::decode(&bad_wire).is_err());

        let unsupported = ProgramSnapshot {
            format_version: bad_version,
            state: Vec::new(),
        };
        prop_assert!(unsupported.encode().is_err());

        let mut ver_wire = Vec::with_capacity(14);
        ver_wire.extend_from_slice(&SNAPSHOT_MAGIC);
        ver_wire.extend_from_slice(&bad_version.to_le_bytes());
        ver_wire.extend_from_slice(&0_u32.to_le_bytes());
        ver_wire.extend_from_slice(&0x811c_9dc5_u32.to_le_bytes());
        prop_assert!(ProgramSnapshot::decode(&ver_wire).is_err());
    }

    /// Upgrading to the same version never invokes `migrate`, returns
    /// `CarriedUnchanged`, and normalizes v1 envelopes to `SNAPSHOT_FORMAT_CURRENT`.
    #[test]
    fn upgrade_same_version_skips_migrate_and_refreshes_envelope(
        state in prop::collection::vec(any::<u8>(), 0..=512),
        version in any::<u32>(),
        start_v1 in any::<bool>(),
    ) {
        let initial = ProgramSnapshot {
            format_version: if start_v1 { SNAPSHOT_FORMAT_V1 } else { SNAPSHOT_FORMAT_CURRENT },
            state: state.clone(),
        };
        let Ok(initial_wire) = initial.encode() else {
            return Err(TestCaseError::fail("initial snapshot encode failed"));
        };
        let mut program = RunningProgram {
            version,
            snapshot: initial_wire,
        };
        let refuse_migrate = |_s: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
            bail!("migrate must not be called for same-version upgrade")
        };
        let Ok(outcome) = upgrade_program(&mut program, version, Some(&refuse_migrate)) else {
            return Err(TestCaseError::fail("same-version upgrade unexpectedly failed"));
        };
        prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
        prop_assert_eq!(program.version, version);

        let Ok(decoded) = ProgramSnapshot::decode(&program.snapshot) else {
            return Err(TestCaseError::fail("committed snapshot failed to decode"));
        };
        prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
        prop_assert_eq!(decoded.state, state);
    }

    /// Upgrading without a `migrate` export carries state byte-for-byte into a
    /// current-format snapshot across any version transition.
    #[test]
    fn upgrade_without_migrate_carries_state_unchanged(
        state in prop::collection::vec(any::<u8>(), 0..=512),
        from_version in any::<u32>(),
        to_version in any::<u32>(),
        start_v1 in any::<bool>(),
    ) {
        let initial = ProgramSnapshot {
            format_version: if start_v1 { SNAPSHOT_FORMAT_V1 } else { SNAPSHOT_FORMAT_CURRENT },
            state: state.clone(),
        };
        let Ok(initial_wire) = initial.encode() else {
            return Err(TestCaseError::fail("initial encode failed"));
        };
        let mut program = RunningProgram {
            version: from_version,
            snapshot: initial_wire,
        };
        let Ok(outcome) = upgrade_program(&mut program, to_version, None) else {
            return Err(TestCaseError::fail("carry-unchanged upgrade failed"));
        };
        prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
        prop_assert_eq!(program.version, to_version);

        let Ok(decoded) = ProgramSnapshot::decode(&program.snapshot) else {
            return Err(TestCaseError::fail("committed snapshot decode failed"));
        };
        prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
        prop_assert_eq!(decoded.state, state);
    }

    /// Probe-then-commit atomicity: when `migrate` succeeds, the new version and
    /// migrated state commit; when `migrate` fails, `program` is rolled back
    /// bit-for-bit to its original version and snapshot bytes.
    #[test]
    fn upgrade_with_migrate_commits_or_rolls_back_atomically(
        state in prop::collection::vec(any::<u8>(), 0..=512),
        migrated in prop::collection::vec(any::<u8>(), 0..=512),
        from_version in any::<u32>(),
        delta in 1_u32..=100,
        should_fail in any::<bool>(),
    ) {
        let to_version = from_version.wrapping_add(delta);
        prop_assume!(to_version != from_version);

        let Ok(initial_wire) = ProgramSnapshot::new(state.clone()).encode() else {
            return Err(TestCaseError::fail("initial encode failed"));
        };
        let mut program = RunningProgram {
            version: from_version,
            snapshot: initial_wire,
        };
        let before = program.clone();

        let migrate_fn = |input: &[u8], from: u32, to: u32| -> anyhow::Result<Vec<u8>> {
            if input != state.as_slice() || from != from_version || to != to_version {
                bail!("unexpected arguments passed to migrate");
            }
            if should_fail {
                bail!("simulated guest migration refusal");
            }
            Ok(migrated.clone())
        };

        let result = upgrade_program(&mut program, to_version, Some(&migrate_fn));
        if should_fail {
            prop_assert!(result.is_err());
            prop_assert_eq!(program, before);
        } else {
            let Ok(outcome) = result else {
                return Err(TestCaseError::fail("valid migration unexpectedly failed"));
            };
            prop_assert_eq!(outcome, UpgradeOutcome::Migrated);
            prop_assert_eq!(program.version, to_version);
            let Ok(decoded) = ProgramSnapshot::decode(&program.snapshot) else {
                return Err(TestCaseError::fail("committed snapshot failed to decode"));
            };
            prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
            prop_assert_eq!(decoded.state, migrated);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4))]

    /// A migration whose output exceeds `MAX_PROGRAM_STATE_BYTES` fails on the
    /// probe and rolls back without mutating `program`.
    #[test]
    fn upgrade_rolls_back_on_oversized_migration_output(
        state in prop::collection::vec(any::<u8>(), 0..=64),
        from_version in 0_u32..1000,
    ) {
        let to_version = from_version.saturating_add(1);
        let Ok(initial_wire) = ProgramSnapshot::new(state).encode() else {
            return Err(TestCaseError::fail("initial encode failed"));
        };
        let mut program = RunningProgram {
            version: from_version,
            snapshot: initial_wire,
        };
        let before = program.clone();
        let oversize = |_s: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
            Ok(vec![0_u8; MAX_PROGRAM_STATE_BYTES + 1])
        };
        prop_assert!(upgrade_program(&mut program, to_version, Some(&oversize)).is_err());
        prop_assert_eq!(program, before);
    }
}
