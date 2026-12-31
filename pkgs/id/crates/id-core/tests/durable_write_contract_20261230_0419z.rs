//! Integration contract tests for [`id_core::durable_write`] atomic replacement,
//! failure stage classification, and `std::error::Error` diagnostics (#3447).

use std::error::Error;
use std::io;
use std::path::{Path, PathBuf};

use id_core::durable_write::{WriteStage, write_durable, write_durable_with_parent_sync};

fn unique_test_dir(label: &str) -> Result<PathBuf, io::Error> {
    let dir = std::env::temp_dir().join(format!(
        "id-core-durable-write-20261230-0419z-{}-{label}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn atomic_replace_and_empty_payload_leave_no_temp_file() -> Result<(), Box<dyn Error>> {
    let dir = unique_test_dir("replace-empty")?;
    let path = dir.join("state.bin");
    let tmp = dir.join("state.bin.tmp");

    write_durable(&path, &tmp, b"alpha-payload")?;
    assert_eq!(std::fs::read(&path)?, b"alpha-payload");
    assert!(!tmp.exists());

    write_durable(&path, &tmp, b"")?;
    assert!(std::fs::read(&path)?.is_empty());
    assert!(!tmp.exists());

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn before_rename_failure_preserves_existing_target_and_exposes_error_source()
-> Result<(), Box<dyn Error>> {
    let dir = unique_test_dir("before-rename")?;
    let path = dir.join("existing.bin");
    let tmp_in_missing_dir = dir.join("missing-subdir").join("existing.bin.tmp");

    write_durable(&path, &dir.join("seed.tmp"), b"original-bytes")?;

    let err = match write_durable(&path, &tmp_in_missing_dir, b"replacement-bytes") {
        Ok(()) => return Err(io::Error::other("expected BeforeRename failure").into()),
        Err(err) => err,
    };

    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert!(err.source().is_some());
    assert!(format!("{err}").contains("BeforeRename"));
    assert_eq!(std::fs::read(&path)?, b"original-bytes");

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn after_rename_sync_failure_installs_new_bytes_and_passes_parent_dir() -> Result<(), Box<dyn Error>>
{
    let dir = unique_test_dir("after-rename")?;
    let path = dir.join("state.json");
    let tmp = dir.join("state.json.tmp");
    let mut observed_dir: Option<PathBuf> = None;

    let err =
        match write_durable_with_parent_sync(&path, &tmp, b"committed-bytes", |parent: &Path| {
            observed_dir = Some(parent.to_path_buf());
            Err(io::Error::other("simulated parent fsync failure"))
        }) {
            Ok(()) => return Err(io::Error::other("expected AfterRename failure").into()),
            Err(err) => err,
        };

    assert_eq!(err.stage(), WriteStage::AfterRename);
    assert!(err.source().is_some());
    assert!(format!("{err}").contains("AfterRename"));
    assert_eq!(observed_dir.as_deref(), Some(dir.as_path()));
    assert_eq!(std::fs::read(&path)?, b"committed-bytes");
    assert!(!tmp.exists());

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
