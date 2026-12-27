//! Private graph document binding and checkpoint lookup (#32506).
//!
//! A collection belongs to one authorized local principal. The host selects
//! the collection after authenticating the caller. Neither an alias nor a
//! document ID can select a filesystem path, grant access, or start a fetch.
use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Result, ensure};
use ed25519_dalek::SigningKey;
use id_core::portable_graph::{file, names::Binding};
use id_store::collab_graph::{Descriptor, DocumentLog};

use super::{GraphStore, Objects};

/// The graph collection holds descriptors and signed names. The private
/// document log stores the checked snapshots and signed author batches.
pub const LOG_FILE: &str = "collab.redb";

fn authorized(log: &DocumentLog, id: &str) -> Result<Descriptor> {
    let descriptor = log.descriptor(id, "private")?;
    ensure!(descriptor.owner.kind == "namespace", "group access requires a membership check");
    Ok(descriptor)
}

impl GraphStore {
    /// Publish an authorized descriptor in its private collection, then use
    /// the ordinary signed name history. Do not put the PM body or a
    /// participant list in a name. A rebinding leaves old pins readable.
    pub fn bind_document(
        &mut self,
        log: &DocumentLog,
        signer: &SigningKey,
        name: &str,
        doc: &str,
        replace: &[String],
        now: i64,
    ) -> Result<Binding> {
        let descriptor = authorized(log, doc)?;
        let bytes = serde_json::to_vec(&descriptor)?;
        let size = u64::try_from(bytes.len())?;
        let (hash, tmp) = self.stage(&mut bytes.as_slice(), size, None)?;
        let object = file(&hash, size, &descriptor.schema, &[], "record")?;
        self.merge(
            &Objects::from([(doc.to_owned(), object)]),
            BTreeMap::from([(hash, tmp.into_temp_path())]),
        )?;
        self.bind_name(signer, name, doc, replace, now)
    }
}

/// Read exact saved bytes, with no automatic winner for conflicting heads.
/// A signed name is scoped to the requested owner. A direct ID needs no
/// graph index, so the original document remains readable after a rebind.
pub fn read(
    root: &Path,
    source: &str,
    owner: Option<&str>,
    revision: Option<&str>,
) -> Result<Vec<u8>> {
    let doc = if let Some(owner) = owner {
        let graph = GraphStore::open_read_only(root)?;
        let bindings = graph.names(owner, Some(source), None, None, None)?;
        let [binding] = bindings.as_slice() else {
            anyhow::bail!("missing or ambiguous signed document name");
        };
        graph.get(&binding.target)?;
        binding.target.clone()
    } else {
        source.to_owned()
    };
    let log = DocumentLog::open_existing(root.join(LOG_FILE))?;
    authorized(&log, &doc)?;
    let (_, bytes) = match revision {
        Some(pin) => log.snapshot(&doc, pin, "private")?,
        None => log.latest(&doc, "private")?,
    };
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_core::portable_graph::cid;
    use id_store::collab_graph::snapshot_bytes;
    use serde_json::json;

    #[test]
    fn document_cat_uses_signed_names_and_checked_pins() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let signer = SigningKey::from_bytes(&[31; 32]);
        let path = "notes/draft";
        let before = json!({"type":"doc","content":[{"type":"paragraph"}]});
        let after = json!({"type":"doc","content":[{"type":"paragraph","content":[
            {"type":"text","text":"late edit"}
        ]}]});
        let make = |id: &str| Descriptor::new(
            &id.repeat(32), "namespace", &cid(b"namespace"), "rich", &cid(b"build"), "private",
        );
        let first = make("11")?;
        let doc = first.id()?;
        let owner = {
            let mut graph = GraphStore::open(root, 4096)?;
            let log = DocumentLog::open(root.join(LOG_FILE))?;
            log.create(&first, &before)?;
            graph.bind_document(&log, &signer, path, &doc, &[], 10)?.owner
        };
        let named = || read(root, path, Some(&owner), None);
        assert_eq!(named()?, snapshot_bytes(&before)?);
        assert_eq!(named()?, read(root, &doc, None, None)?);
        assert!(read(root, path, Some(&"00".repeat(32)), None).is_err());
        assert!(read(root, &doc, None, Some(&"ff".repeat(32))).is_err());
        {
            let mut graph = GraphStore::open(root, 4096)?;
            let log = DocumentLog::open(root.join(LOG_FILE))?;
            let second = make("22")?;
            log.create(&second, &after)?;
            graph.bind_document(&log, &signer, path, &second.id()?, &[], 20)?;
        }
        assert_eq!(named()?, snapshot_bytes(&after)?);
        assert_eq!(read(root, &doc, None, None)?, snapshot_bytes(&before)?);
        {
            let log = DocumentLog::open(root.join(LOG_FILE))?;
            for branch in ["33", "44"] {
                log.checkpoint(&doc, &branch.repeat(32), std::slice::from_ref(&first.origin), None, &after)?;
            }
        }
        assert!(read(root, &doc, None, None).is_err());
        assert_eq!(read(root, &doc, None, Some(&first.origin))?, snapshot_bytes(&before)?);
        Ok(())
    }
}
