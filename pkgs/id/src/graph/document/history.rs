//! Read-only navigation across signed native checkpoints and their
//! Explorer identities. No graph index or editor executable is opened.
use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Result, ensure};
use id_core::portable_graph::{cid, digest, file, validate};
use id_store::collab_graph::{DocumentLog, Snapshot};
use serde::Serialize;
use serde_json::{Value, json};

use super::{LOG_FILE, note_public_key};

// Keep the wire order used by graphDocumentRevision in collab-graph-fork.ts.
// The same PM bytes at two signed checkpoints have distinct source records.
#[derive(Serialize)]
struct Source<'a> {
    schema: &'static str,
    doc: &'a str,
    head: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Join<'a> {
    schema: &'static str,
    doc: &'a str,
    base: &'a str,
    left: &'a str,
    right: &'a str,
    base_head: &'a str,
    parents: &'a [String],
}

fn object(s: &Snapshot, schema: &str, source: &impl Serialize) -> Result<String> {
    let bytes = serde_json::to_vec(source)?;
    let locator = validate(&file(
        &cid(&bytes),
        u64::try_from(bytes.len())?,
        schema,
        &[],
        "record",
    )?)?;
    validate(&file(
        &s.snapshot,
        s.bytes,
        &s.schema,
        &[locator],
        "record",
    )?)
}

/// List every current head and its signed provenance. Do not infer a
/// winner, materialize PM bodies or confer authority on a catalog ID.
pub fn history(
    root: &Path,
    doc: &str,
    note_owner: &str,
    editor_build: &str,
    authority: &str,
) -> Result<Value> {
    let log = DocumentLog::open_existing(root.join(LOG_FILE))?;
    verified(&log, doc, note_owner, editor_build, authority)
}

// Use the already open log during private admission. Never take a
// checkpoint-to-catalog mapping from the imported decision.
pub(super) fn verified(
    log: &DocumentLog,
    doc: &str,
    note_owner: &str,
    editor_build: &str,
    authority: &str,
) -> Result<Value> {
    let owner = note_public_key(note_owner)?;
    digest(authority)?;
    let history = log.verified_history(doc, owner, "private", editor_build, |batch| {
        batch.doc == doc && batch.author == note_owner && batch.authority == authority
    })?;
    let d = &history.descriptor;
    let mut revisions = BTreeMap::new();
    for (id, record) in &history.revisions {
        let s = &record.snapshot;
        let source = Source {
            schema: "id.collab.revision/v1",
            doc,
            head: id,
        };
        let checkpoint = object(s, source.schema, &source)?;
        let (target, merge) = match &record.merge {
            None => (checkpoint.clone(), Value::Null),
            Some((receipt, position)) => {
                let [base, left, right] = &receipt.objects;
                let join = Join {
                    schema: "id.collab.merge-parents/v1",
                    doc,
                    base,
                    left,
                    right,
                    base_head: &receipt.base,
                    parents: &s.parents,
                };
                let target = object(s, join.schema, &join)?;
                ensure!(target == receipt.target, "catalog merge target mismatch");
                (
                    target,
                    json!({
                        "receipt": receipt,
                        "changelog": {"sequence": position.seq, "hash": position.hash.to_string()},
                    }),
                )
            }
        };
        revisions.insert(
            id.clone(),
            json!({
                "parents": s.parents, "snapshot": s.snapshot, "bytes": s.bytes,
                "object": target, "checkpointObject": checkpoint, "merge": merge,
            }),
        );
    }
    for record in history.revisions.values() {
        if let Some((receipt, _)) = &record.merge {
            let pins = std::iter::once(&receipt.base).chain(record.snapshot.parents.iter());
            for (pin, expected) in pins.zip(receipt.objects.iter()) {
                // A later fork may use the previously published merge or
                // register that same signed checkpoint as a fresh base.
                ensure!(
                    revisions.get(pin).is_some_and(|row| {
                        row["object"] == *expected || row["checkpointObject"] == *expected
                    }),
                    "catalog revision mismatch"
                );
            }
        }
    }
    Ok(json!({
        "doc": doc, "namespace": d.owner.id, "owner": note_owner, "origin": d.origin,
        "editorBuild": editor_build, "heads": history.heads, "revisions": revisions,
    }))
}
