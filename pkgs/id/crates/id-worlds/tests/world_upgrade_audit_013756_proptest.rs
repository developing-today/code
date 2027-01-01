//! Property-based and boundary audit tests for `id_worlds::world::upgrade`
//! (`pkgs/id/crates/id-worlds/src/world/upgrade.rs`).
//!
//! Refs #1066, Refs #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use anyhow::{Result, bail};
use id_worlds::world::{
    MAX_PROGRAM_STATE_BYTES, ProgramSnapshot, RunningProgram, SNAPSHOT_FORMAT_CURRENT,
    SNAPSHOT_FORMAT_V1, SNAPSHOT_MAGIC, UpgradeOutcome, upgrade_program,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn snapshot_v1_and_v2_round_trip_and_wire_length_invariants(
        state in prop::collection::vec(any::<u8>(), 0..=4_096),
        use_v1 in any::<bool>(),
    ) {
        let format_version = if use_v1 {
            SNAPSHOT_FORMAT_V1
        } else {
            SNAPSHOT_FORMAT_CURRENT
        };
        let snapshot = ProgramSnapshot {
            format_version,
            state: state.clone(),
        };

        let wire = snapshot.encode().unwrap();
        prop_assert!(wire.starts_with(&SNAPSHOT_MAGIC));
        let expected_len = if use_v1 {
            5 + state.len()
        } else {
            14 + state.len()
        };
        prop_assert_eq!(wire.len(), expected_len);

        let decoded = ProgramSnapshot::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &snapshot);

        let re_encoded = decoded.encode().unwrap();
        prop_assert_eq!(re_encoded, wire);
    }

    #[test]
    fn v2_single_byte_corruption_truncation_and_trailing_bytes_fail_decode(
        state in prop::collection::vec(any::<u8>(), 0..=1_024),
        flip_idx_raw in any::<usize>(),
        bit_mask in 1u8..=255u8,
        drop_tail in 1usize..=14usize,
        extra in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let wire = ProgramSnapshot::new(state).encode().unwrap();

        // Single-byte mutation fails decode for every position/mask except the known
        // byte-4 ambiguity where `2 ^ 3 == 1` dispatches to the legacy v1 layout.
        let flip_idx = flip_idx_raw % wire.len();
        if !(flip_idx == 4 && (wire[4] ^ bit_mask) == 1) {
            let mut corrupted = wire.clone();
            corrupted[flip_idx] ^= bit_mask;
            prop_assert!(
                ProgramSnapshot::decode(&corrupted).is_err(),
                "flip at index {flip_idx} with mask {bit_mask:#x} unexpectedly decoded"
            );
        }

        // Any truncation of the v2 wire buffer must fail decode.
        let truncated_len = wire.len().saturating_sub(drop_tail);
        prop_assert!(ProgramSnapshot::decode(&wire[..truncated_len]).is_err());

        // Any trailing bytes appended to a v2 wire buffer must fail decode.
        let mut extended = wire;
        extended.extend_from_slice(&extra);
        prop_assert!(ProgramSnapshot::decode(&extended).is_err());
    }

    #[test]
    fn upgrade_program_atomic_commit_or_bit_exact_rollback(
        initial_state in prop::collection::vec(any::<u8>(), 0..=512),
        start_v1 in any::<bool>(),
        from_ver in any::<u32>(),
        to_ver in any::<u32>(),
        mode in 0u8..=2u8,
    ) {
        let initial_snapshot = ProgramSnapshot {
            format_version: if start_v1 {
                SNAPSHOT_FORMAT_V1
            } else {
                SNAPSHOT_FORMAT_CURRENT
            },
            state: initial_state.clone(),
        };
        let mut program = RunningProgram {
            version: from_ver,
            snapshot: initial_snapshot.encode().unwrap(),
        };
        let before = program.clone();

        let ok_migrate = |state: &[u8], from: u32, to: u32| -> Result<Vec<u8>> {
            let mut out = Vec::with_capacity(8 + state.len());
            out.extend_from_slice(&from.to_le_bytes());
            out.extend_from_slice(&to.to_le_bytes());
            out.extend_from_slice(state);
            Ok(out)
        };
        let err_migrate = |_: &[u8], _: u32, _: u32| -> Result<Vec<u8>> {
            bail!("synthetic migration failure")
        };

        match mode {
            0 => {
                let outcome = upgrade_program(&mut program, to_ver, None).unwrap();
                prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
                prop_assert_eq!(program.version, to_ver);
                let decoded = ProgramSnapshot::decode(&program.snapshot).unwrap();
                prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
                prop_assert_eq!(decoded.state, initial_state);
            }
            1 => {
                let outcome = upgrade_program(&mut program, to_ver, Some(&ok_migrate)).unwrap();
                prop_assert_eq!(program.version, to_ver);
                let decoded = ProgramSnapshot::decode(&program.snapshot).unwrap();
                prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
                if to_ver == from_ver {
                    prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
                    prop_assert_eq!(decoded.state, initial_state);
                } else {
                    prop_assert_eq!(outcome, UpgradeOutcome::Migrated);
                    let mut expected = Vec::with_capacity(8 + initial_state.len());
                    expected.extend_from_slice(&from_ver.to_le_bytes());
                    expected.extend_from_slice(&to_ver.to_le_bytes());
                    expected.extend_from_slice(&initial_state);
                    prop_assert_eq!(decoded.state, expected);
                }
            }
            _ => {
                let res = upgrade_program(&mut program, to_ver, Some(&err_migrate));
                if to_ver == from_ver {
                    // Same-version path bypasses `migrate` and refreshes the envelope to v2.
                    let outcome = res.unwrap();
                    prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
                    prop_assert_eq!(program.version, from_ver);
                    let decoded = ProgramSnapshot::decode(&program.snapshot).unwrap();
                    prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
                    prop_assert_eq!(decoded.state, initial_state);
                } else {
                    prop_assert!(res.is_err());
                    prop_assert_eq!(program, before);
                }
            }
        }
    }
}

#[test]
fn unsupported_versions_corrupt_live_snapshot_and_v1_byte4_ambiguity() {
    // Unsupported format versions fail encode().
    for bad_ver in [0u16, 3, 257, u16::MAX] {
        let snap = ProgramSnapshot {
            format_version: bad_ver,
            state: b"abc".to_vec(),
        };
        assert!(
            snap.encode().is_err(),
            "version {bad_ver} should fail encode"
        );
    }

    // Empty, short, bad-magic, and 11..=13-byte v2 buffers all fail decode().
    assert!(ProgramSnapshot::decode(&[]).is_err());
    assert!(ProgramSnapshot::decode(b"IDW").is_err());
    assert!(ProgramSnapshot::decode(b"XXXX\x01abc").is_err());
    for len in 10..=13 {
        let mut short_v2 = vec![0u8; len];
        short_v2[..4].copy_from_slice(&SNAPSHOT_MAGIC);
        short_v2[4..6].copy_from_slice(&SNAPSHOT_FORMAT_CURRENT.to_le_bytes());
        assert!(
            ProgramSnapshot::decode(&short_v2).is_err(),
            "short v2 length {len} should fail decode"
        );
    }

    // Unsupported v2 format version with valid length fails decode().
    let mut bad_v3 = Vec::new();
    bad_v3.extend_from_slice(&SNAPSHOT_MAGIC);
    bad_v3.extend_from_slice(&3u16.to_le_bytes());
    bad_v3.extend_from_slice(&0u32.to_le_bytes());
    bad_v3.extend_from_slice(&0u32.to_le_bytes());
    assert!(ProgramSnapshot::decode(&bad_v3).is_err());

    // Corrupted live snapshot fails upgrade_program without mutating program.
    let mut broken = RunningProgram {
        version: 7,
        snapshot: b"not-a-snapshot".to_vec(),
    };
    let before = broken.clone();
    let noop_migrate = |s: &[u8], _: u32, _: u32| -> Result<Vec<u8>> { Ok(s.to_vec()) };
    assert!(upgrade_program(&mut broken, 8, Some(&noop_migrate)).is_err());
    assert_eq!(broken, before);

    // Document current byte-4 dispatch behavior: flipping byte 4 from 2 to 1 turns a v2
    // wire buffer into a syntactically valid v1 snapshot (see PROPOSED_ISSUES.md).
    let mut wire = ProgramSnapshot::new(b"hello".to_vec()).encode().unwrap();
    wire[4] ^= 0x03;
    let misparsed = ProgramSnapshot::decode(&wire).unwrap();
    assert_eq!(misparsed.format_version, SNAPSHOT_FORMAT_V1);
}

#[test]
fn exact_max_state_bound_succeeds_and_plus_one_fails_without_mutation() {
    let max_state = vec![0x5au8; MAX_PROGRAM_STATE_BYTES];

    // Exact bound succeeds for both v1 and v2 encode/decode.
    for format_version in [SNAPSHOT_FORMAT_V1, SNAPSHOT_FORMAT_CURRENT] {
        let snap = ProgramSnapshot {
            format_version,
            state: max_state.clone(),
        };
        let wire = snap.encode().unwrap();
        let decoded = ProgramSnapshot::decode(&wire).unwrap();
        assert_eq!(decoded.format_version, format_version);
        assert_eq!(decoded.state.len(), MAX_PROGRAM_STATE_BYTES);
    }

    // Bound + 1 fails encode() for both formats and decode() for crafted v1.
    let over_state = vec![0x5au8; MAX_PROGRAM_STATE_BYTES + 1];
    for format_version in [SNAPSHOT_FORMAT_V1, SNAPSHOT_FORMAT_CURRENT] {
        let snap = ProgramSnapshot {
            format_version,
            state: over_state.clone(),
        };
        assert!(snap.encode().is_err());
    }
    let mut crafted_v1 = Vec::with_capacity(5 + MAX_PROGRAM_STATE_BYTES + 1);
    crafted_v1.extend_from_slice(&SNAPSHOT_MAGIC);
    crafted_v1.push(1);
    crafted_v1.extend_from_slice(&over_state);
    assert!(ProgramSnapshot::decode(&crafted_v1).is_err());

    // upgrade_program commits at exact bound and rolls back at bound + 1.
    let mut program = RunningProgram {
        version: 1,
        snapshot: ProgramSnapshot::new(b"seed".to_vec()).encode().unwrap(),
    };
    let to_max =
        |_: &[u8], _: u32, _: u32| -> Result<Vec<u8>> { Ok(vec![0xa5u8; MAX_PROGRAM_STATE_BYTES]) };
    let outcome = upgrade_program(&mut program, 2, Some(&to_max)).unwrap();
    assert_eq!(outcome, UpgradeOutcome::Migrated);
    assert_eq!(program.version, 2);
    assert_eq!(
        ProgramSnapshot::decode(&program.snapshot)
            .unwrap()
            .state
            .len(),
        MAX_PROGRAM_STATE_BYTES
    );

    let before = program.clone();
    let to_over = |_: &[u8], _: u32, _: u32| -> Result<Vec<u8>> {
        Ok(vec![0xa5u8; MAX_PROGRAM_STATE_BYTES + 1])
    };
    assert!(upgrade_program(&mut program, 3, Some(&to_over)).is_err());
    assert_eq!(program, before);
}
