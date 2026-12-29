//! #32506. Exercise the actual binary against the document host's
//! on-disk format. No web server, remote fallback or ambient data store.
use std::process::Command;

use anyhow::{Context, Result};
use ed25519_dalek::SigningKey;
use id::graph::{GraphStore, document::LOG_FILE};
use id_core::portable_graph::cid;
use id_store::collab_graph::{Descriptor, DocumentLog, snapshot_bytes, witness::NoteWitness};
use serde_json::json;

#[expect(clippy::expect_used)]
fn id_command() -> Command {
    let executable = std::env::var_os("CARGO_BIN_EXE_id")
        .or_else(|| option_env!("CARGO_BIN_EXE_id").map(Into::into))
        .expect("Cargo or the test runner must provide CARGO_BIN_EXE_id");
    Command::new(executable)
}

#[test]
fn cat_by_descriptor_and_signed_name() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let template = Descriptor::new(
        &"01".repeat(32),
        "namespace",
        &cid(b"test namespace"),
        "rich",
        &cid(b"editor build"),
        "private",
    )?;
    let pm = json!({"type":"doc","content":[{"type":"paragraph","content":[
        {"type":"text","text":"draft \u{1f381}"}
    ]}]});
    let author = p2panda_core::SigningKey::from_bytes(&[61; 32]);
    let owner_key = *author.verifying_key().as_bytes();
    let principal = id_core::hex::hex_encode(&owner_key);
    let (doc, evidence) = NoteWitness::create(&author, &template, &pm, [9; 32])?;
    let id = doc.id()?;
    let owner = {
        let log = DocumentLog::open(root.join(LOG_FILE))?;
        log.save_verified(&doc, &[], None, &pm, &evidence, owner_key, |_, _, bytes| {
            anyhow::ensure!(bytes == snapshot_bytes(&pm)?);
            Ok(())
        })?;
        let key = SigningKey::from_bytes(&[8; 32]);
        GraphStore::open(root, 4096)?
            .bind_document(&log, &key, "drafts/team", &id, &[], 17)?
            .owner
    };
    let cat = |args: &[&str]| {
        id_command()
            .args(["cat", "--document-store"])
            .arg(root)
            .args(["--document-key", &principal])
            .args(args)
            .output()
    };
    let expected = snapshot_bytes(&pm)?;
    for output in [
        cat(&[&id])?,
        cat(&["--document-owner", &owner, "drafts/team"])?,
    ] {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, expected);
    }
    let denied = cat(&["--document-owner", &owner, "other/draft"])?;
    assert!(!denied.status.success() && denied.stdout.is_empty());
    Ok(())
}

/// Consume the *same* signed database and receipt produced by the private
/// web host. No second save or reconstruction from the expected PM value.
#[test]
#[ignore = "requires the signed editor round trip from id-web in the same checkout"]
fn cat_reads_verified_editor_revision() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("ID_GRAPH_COLLECTION")?);
    let receipt: serde_json::Value =
        serde_json::from_slice(&std::fs::read(std::env::var("ID_GRAPH_EDITOR_READ")?)?)?;
    let id = receipt["initial"]["doc"]
        .as_str()
        .context("receipt missing initial.doc string")?;
    let head = receipt["checkpoint"]["head"]
        .as_str()
        .context("receipt missing checkpoint.head string")?;
    let key = *p2panda_core::SigningKey::from_bytes(&[10; 32])
        .verifying_key()
        .as_bytes();
    let principal = id_core::hex::hex_encode(&key);
    assert_eq!(receipt["batch"]["author"], principal);
    assert_ne!(receipt["initial"]["head"], head);
    let expected = snapshot_bytes(&receipt["pm"])?;
    let publisher = {
        let log = DocumentLog::open_existing(root.join(LOG_FILE))?;
        let (checkpoint, bytes) = log.verified_snapshot(id, None, key, "private")?;
        assert_eq!(serde_json::to_value(checkpoint)?, receipt["checkpoint"]);
        assert_eq!(bytes, expected);
        GraphStore::open(&root, 4096)?
            .bind_document(
                &log,
                &SigningKey::from_bytes(&[8; 32]),
                "notes/team",
                id,
                &[],
                17,
            )?
            .owner
    };
    let cat = |key: &str, args: &[&str]| {
        id_command()
            .args(["cat", "--document-store"])
            .arg(&root)
            .args(["--document-key", key])
            .args(args)
            .output()
    };
    let name = ["--document-owner", &publisher, "notes/team"];
    for output in [
        cat(&principal, &[id])?,
        cat(&principal, &name)?,
        cat(&principal, &["--document-head", head, id])?,
    ] {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, expected);
    }
    let denied = cat(&publisher, &name)?;
    assert!(!denied.status.success() && denied.stdout.is_empty());
    Ok(())
}
