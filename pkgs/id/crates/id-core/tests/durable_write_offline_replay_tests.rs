//! Defensive offline-replay verification tests for `id_core::durable_write`.
//!
//! Pins atomic checkpoint replacement across sequential replays (including empty
//! and binary NUL-containing payloads), stale temp-file recovery, `BeforeRename`
//! vs `AfterRename` stage reporting, parent-directory sync targeting, error
//! `Display`/`source()` chaining, and current `tmp == path` / orphan-temp
//! boundaries (`Refs #3447`).

use std::error::Error as _;
use std::fs;
use std::io;
use std::path::PathBuf;

use id_core::durable_write::{WriteStage, write_durable, write_durable_with_parent_sync};

#[test]
fn offline_replay_write_durable_creates_and_replaces_atomically_across_replays()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("replay-checkpoint.bin");
    let tmp = dir.path().join("replay-checkpoint.bin.tmp");

    write_durable(&path, &tmp, b"epoch-1:seq-10")?;
    assert_eq!(fs::read(&path)?, b"epoch-1:seq-10");
    assert!(!tmp.exists());

    write_durable(&path, &tmp, b"")?;
    assert_eq!(fs::read(&path)?, b"");
    assert!(!tmp.exists());

    let binary_payload = b"\x00\xffreplay-checkpoint-v3\x00\x01\x02";
    write_durable(&path, &tmp, binary_payload)?;
    assert_eq!(fs::read(&path)?, binary_payload);
    assert!(!tmp.exists());
    Ok(())
}

#[test]
fn offline_replay_overwrites_stale_tmp_from_prior_crashed_attempt()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");

    fs::write(
        &tmp,
        b"stale-partial-write-from-crash-with-extra-trailing-bytes",
    )?;
    write_durable(&path, &tmp, b"clean-v2")?;

    assert_eq!(fs::read(&path)?, b"clean-v2");
    assert!(!tmp.exists());
    Ok(())
}

#[test]
fn offline_replay_preserves_existing_target_when_tmp_parent_missing()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state.bin");
    let missing_tmp = dir.path().join("does-not-exist").join("state.bin.tmp");

    fs::write(&path, b"committed-checkpoint")?;

    let err = match write_durable(&path, &missing_tmp, b"uncommitted") {
        Ok(()) => return Err(io::Error::other("expected BeforeRename error").into()),
        Err(err) => err,
    };

    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert!(err.source().is_some());
    assert!(format!("{err}").contains("BeforeRename"));
    assert_eq!(fs::read(&path)?, b"committed-checkpoint");
    assert!(!missing_tmp.exists());
    Ok(())
}

#[test]
fn offline_replay_rename_failure_skips_parent_sync_and_pins_orphan_tmp()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("missing-subdir").join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");

    let mut sync_called = false;
    let err = match write_durable_with_parent_sync(&path, &tmp, b"staged-bytes", |_| {
        sync_called = true;
        Ok(())
    }) {
        Ok(()) => return Err(io::Error::other("expected rename failure").into()),
        Err(err) => err,
    };

    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert!(!sync_called);
    assert!(!path.exists());
    // Pins current boundary: failed rename leaves the synced temp file on disk.
    assert!(tmp.exists());
    assert_eq!(fs::read(&tmp)?, b"staged-bytes");
    Ok(())
}

#[test]
fn offline_replay_parent_sync_receives_exact_parent_dir_on_success()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let nested = dir.path().join("nested").join("replay");
    fs::create_dir_all(&nested)?;
    let path = nested.join("head.bin");
    let tmp = nested.join("head.bin.tmp");

    let mut observed_dir: Option<PathBuf> = None;
    write_durable_with_parent_sync(&path, &tmp, b"head-42", |parent| {
        observed_dir = Some(parent.to_path_buf());
        Ok(())
    })?;

    assert_eq!(observed_dir.as_deref(), Some(nested.as_path()));
    assert_eq!(fs::read(&path)?, b"head-42");
    assert!(!tmp.exists());
    Ok(())
}

#[test]
fn offline_replay_after_rename_sync_error_keeps_installed_target_and_removes_tmp()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");

    write_durable(&path, &tmp, b"old-checkpoint")?;

    let err = match write_durable_with_parent_sync(&path, &tmp, b"new-checkpoint", |_| {
        Err(io::Error::other("simulated parent fsync failure"))
    }) {
        Ok(()) => return Err(io::Error::other("expected AfterRename error").into()),
        Err(err) => err,
    };

    assert_eq!(err.stage(), WriteStage::AfterRename);
    assert_eq!(fs::read(&path)?, b"new-checkpoint");
    assert!(!tmp.exists());
    Ok(())
}

#[test]
fn offline_replay_pins_tmp_equals_path_non_atomic_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    // Pins current contract boundary: passing tmp == path truncates and
    // overwrites path in place rather than rejecting aliasing upfront.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("aliased-state.bin");

    fs::write(&path, b"original-durable-state")?;
    write_durable(&path, &path, b"in-place-overwrite")?;

    assert_eq!(fs::read(&path)?, b"in-place-overwrite");
    Ok(())
}

#[test]
fn offline_replay_error_display_and_source_chain_for_both_stages()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;

    let before_err = match write_durable(
        &dir.path().join("state.bin"),
        &dir.path().join("absent").join("state.bin.tmp"),
        b"x",
    ) {
        Ok(()) => return Err(io::Error::other("expected BeforeRename error").into()),
        Err(err) => err,
    };
    assert_eq!(before_err.stage(), WriteStage::BeforeRename);
    let before_display = format!("{before_err}");
    assert!(before_display.contains("durable write failed BeforeRename:"));
    assert!(before_err.source().is_some());

    let after_err = match write_durable_with_parent_sync(
        &dir.path().join("state2.bin"),
        &dir.path().join("state2.bin.tmp"),
        b"y",
        |_| Err(io::Error::other("dir-fsync-eio")),
    ) {
        Ok(()) => return Err(io::Error::other("expected AfterRename error").into()),
        Err(err) => err,
    };
    assert_eq!(after_err.stage(), WriteStage::AfterRename);
    let after_display = format!("{after_err}");
    assert!(after_display.contains("durable write failed AfterRename:"));
    assert!(after_display.contains("dir-fsync-eio"));
    let src = match after_err.source() {
        Some(src) => src,
        None => return Err(io::Error::other("missing error source").into()),
    };
    assert!(format!("{src}").contains("dir-fsync-eio"));
    Ok(())
}
