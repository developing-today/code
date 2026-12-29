//! Owner-local discovery of signed document forks. A mutable head list
//! alone cannot establish that every admitted sibling is accounted for.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use redb::{ReadableDatabase as _, ReadableTable};

use super::{Dag, authenticated, walk};
use crate::collab_graph::witness::{NoteWitness, merge::MergeReceipt, slot};
use crate::collab_graph::{
    Batch, Descriptor, DocumentLog, RECORDS, Snapshot, close, descriptor, get,
};
use crate::talk_page::Checkpoint;

/// Verified commitments only. Opening content still requires a checked
/// snapshot read. Replaying a transform requires its signed catalog input.
#[derive(Debug)]
pub struct RecordedRevision {
    /// Snapshot metadata authenticated by the note owner.
    pub snapshot: Snapshot,
    /// Catalog decision and matching signed changelog position, if any.
    pub merge: Option<(MergeReceipt, Checkpoint)>,
}

/// All signed branches in one bounded store view. No member is preferred.
#[derive(Debug)]
pub struct DocumentHistory {
    /// Checked in the same read transaction as every returned revision.
    pub descriptor: Descriptor,
    /// Current signed tips, in ID order.
    pub heads: BTreeSet<String>,
    /// Including earlier checkpoints, indexed by signed note operation ID.
    pub revisions: BTreeMap<String, RecordedRevision>,
}

fn complete(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    prefix: &str,
    dag: &Dag,
) -> Result<()> {
    let mut expected = dag.keys();
    for item in rows.range(prefix..)? {
        let (name, _) = item?;
        let Some(head) = name.value().strip_prefix(prefix) else {
            break;
        };
        ensure!(
            expected.next().is_some_and(|id| id == head),
            "unaccounted document revision"
        );
    }
    ensure!(expected.next().is_none(), "missing document revision");
    Ok(())
}

impl DocumentLog {
    /// Authenticate the complete local head set and its history, including
    /// signed edit batches and the position of every reviewed merge. The
    /// trusted host must separately confirm the reader and historical grant.
    pub fn verified_history(
        &self,
        doc: &str,
        owner: [u8; 32],
        ceiling: &str,
        build: &str,
        authorized: impl FnMut(&Batch) -> bool,
    ) -> Result<DocumentHistory> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, doc, ceiling)?;
        ensure!(
            d.owner.kind == "namespace" && d.editor.build == build,
            "unexpected document authority"
        );
        let key = format!("{doc}/heads");
        ensure!(
            rows.get(key.as_str())?
                .is_some_and(|row| row.value().len() <= 256 * 68),
            "missing or oversized document heads"
        );
        let pins: Vec<String> = get(&rows, &key)?.context("missing document heads")?;
        ensure!(
            !pins.is_empty() && pins.len() <= 256,
            "document head budget"
        );
        let mut dag = Dag::new();
        for pin in &pins {
            walk(&rows, doc, &d, pin, &mut dag)?;
        }
        complete(&rows, &format!("{doc}/revision/"), &dag)?;
        complete(&rows, &format!("{doc}/admitted/"), &dag)?;
        let heads = authenticated(&rows, &d, &dag, owner, authorized)?.heads;
        ensure!(
            pins.iter().eq(heads.iter()),
            "signed document heads changed"
        );
        let mut positions = close::merge::positions(&rows, &d, owner)?;
        let mut revisions = BTreeMap::new();
        for (id, snapshot) in dag {
            let witness: NoteWitness = get(&rows, &slot(doc, &id))?.context("missing witness")?;
            let merge = match (witness.merge, positions.remove(&id)) {
                (None, None) => None,
                (Some(receipt), Some(point)) => Some((receipt, point)),
                _ => anyhow::bail!("missing merge commitment"),
            };
            revisions.insert(id, RecordedRevision { snapshot, merge });
        }
        ensure!(positions.is_empty(), "unknown signed merge");
        Ok(DocumentHistory {
            descriptor: d,
            heads,
            revisions,
        })
    }
}
