//! #32506. Exercise the actual binary against the document host's
//! on-disk format. No web server, remote fallback or ambient data store.
use std::process::Command;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id::graph::{GraphStore, document::LOG_FILE};
use id_core::portable_graph::cid;
use id_store::collab_graph::{Descriptor, DocumentLog, snapshot_bytes};
use serde_json::json;

#[test]
fn cat_by_descriptor_and_signed_name() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let doc = Descriptor::new(
        &"01".repeat(32), "namespace", &cid(b"test namespace"),
        "rich", &cid(b"editor build"), "private",
    )?;
    let id = doc.id()?;
    let pm = json!({"type":"doc","content":[{"type":"paragraph","content":[
        {"type":"text","text":"draft \u{1f381}"}
    ]}]});
    let owner = {
        let log = DocumentLog::open(root.join(LOG_FILE))?;
        log.create(&doc, &pm)?;
        let key = SigningKey::from_bytes(&[8; 32]);
        GraphStore::open(root, 4096)?
            .bind_document(&log, &key, "drafts/team", &id, &[], 17)?
            .owner
    };
    let cat = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_id"))
            .args(["cat", "--document-store"])
            .arg(root)
            .args(args)
            .output()
    };
    let expected = snapshot_bytes(&pm)?;
    for output in [cat(&[&id])?, cat(&["--document-owner", &owner, "drafts/team"])?] {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(output.stdout, expected);
    }
    let denied = cat(&["--document-owner", &owner, "other/draft"])?;
    assert!(!denied.status.success() && denied.stdout.is_empty());
    Ok(())
}
