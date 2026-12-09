#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    MAX_PROGRAM_STATE_BYTES, ProgramSnapshot, RunningProgram, SNAPSHOT_FORMAT_CURRENT,
    SNAPSHOT_FORMAT_V1, SNAPSHOT_MAGIC, UpgradeOutcome, upgrade_program,
};

#[test]
fn program_snapshot_encodes_and_decodes_cleanly() {
    assert_eq!(SNAPSHOT_MAGIC, *b"IDWS");
    assert_eq!(SNAPSHOT_FORMAT_V1, 1);
    assert_eq!(SNAPSHOT_FORMAT_CURRENT, 2);
    assert_eq!(MAX_PROGRAM_STATE_BYTES, 4 * 1024 * 1024);

    let snap = ProgramSnapshot::new(b"hello-state".to_vec());
    let encoded = snap.encode().unwrap();
    assert!(encoded.starts_with(&SNAPSHOT_MAGIC));
    let decoded = ProgramSnapshot::decode(&encoded).unwrap();
    assert_eq!(decoded.state, b"hello-state");
    assert!(ProgramSnapshot::decode(b"BAD!").is_err());
}

#[test]
fn upgrade_program_carries_unchanged_without_migrator_and_migrates_with_one() {
    let mut prog = RunningProgram {
        version: "v1".to_owned(),
        snapshot: ProgramSnapshot::new(b"old".to_vec()),
    };
    let out = upgrade_program(&mut prog, "v2", None).unwrap();
    assert_eq!(out, UpgradeOutcome::CarriedUnchanged);
    assert_eq!(prog.version, "v2");
    assert_eq!(prog.snapshot.state, b"old");

    let mut prog2 = RunningProgram {
        version: "v2".to_owned(),
        snapshot: ProgramSnapshot::new(b"old".to_vec()),
    };
    let migrator = |state: &[u8]| -> anyhow::Result<Vec<u8>> {
        let mut out = state.to_vec();
        out.extend_from_slice(b"-v3");
        Ok(out)
    };
    let out2 = upgrade_program(&mut prog2, "v3", Some(&migrator)).unwrap();
    assert_eq!(out2, UpgradeOutcome::Migrated);
    assert_eq!(prog2.version, "v3");
    assert_eq!(prog2.snapshot.state, b"old-v3");
}
