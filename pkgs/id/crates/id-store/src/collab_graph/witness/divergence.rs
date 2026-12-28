//! Bounded ancestry and signed step paths for document fork review (#32509).
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use redb::{ReadableDatabase as _, ReadableTable};
use serde::Serialize;
use serde_json::Value;

use super::{GroupRoles, NoteCheckpoints, NoteOp, admitted, hash, scoped};
use crate::collab_graph::{
    Batch, Descriptor, DocumentLog, RECORDS, Snapshot, author, descriptor, revision, snapshot_bytes,
};

const MAX_BYTES: usize = 4 * 1024 * 1024;
type Dag = BTreeMap<String, Snapshot>;

/// One signed operation projected for the pinned editor.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeBatch {
    /// Hash of the exact signed header.
    pub operation: String,
    /// PM position in this batch's session.
    pub base_version: u64,
    /// Original tag-1 client frame, with no re-encoding.
    #[serde(with = "serde_bytes")]
    pub frame: Vec<u8>,
}

/// A checkpoint with its verified canonical PM bytes decoded as JSON.
#[derive(Debug, Serialize)]
pub struct MergeTip {
    /// Signed note operation ID.
    pub head: String,
    /// ProseMirror document.
    pub pm: Value,
}

/// Ordered post-base edits and their expected final state.
#[derive(Debug, Serialize)]
pub struct MergeBranch {
    /// Exact branch pin.
    #[serde(flatten)]
    pub tip: MergeTip,
    /// Authenticated suffix, in replay order.
    pub batches: Vec<MergeBatch>,
}

/// Editor input only. The host checks the two folds and all choices again
/// under current authorization before admitting a signed resolution.
#[derive(Debug, Serialize)]
pub struct Divergence {
    /// Descriptor graph ID.
    pub doc: String,
    /// Pinned schema mode.
    pub mode: String,
    /// Unique closest common ancestor.
    pub base: MergeTip,
    /// First proposed parent.
    pub left: MergeBranch,
    /// Second proposed parent.
    pub right: MergeBranch,
}

fn walk(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    d: &Descriptor,
    tip: &str,
    dag: &mut Dag,
) -> Result<BTreeSet<String>> {
    let mut pending = vec![tip.to_owned()];
    let mut path = BTreeSet::new();
    while let Some(head) = pending.pop() {
        if !path.insert(head.clone()) {
            continue;
        }
        if !dag.contains_key(&head) {
            ensure!(dag.len() < 256, "document ancestry budget");
            dag.insert(head.clone(), revision(rows, doc, &head, d)?);
        }
        pending.extend(dag[&head].parents.iter().cloned());
    }
    Ok(path)
}

fn common(dag: &Dag, left: &BTreeSet<String>, right: &BTreeSet<String>) -> Result<String> {
    // Every parent of a common revision is also common. Remove exactly
    // those older revisions without relying on distance or traversal order.
    let mut bases = left.intersection(right).collect::<BTreeSet<_>>();
    for key in left.intersection(right) {
        for parent in &dag[key].parents {
            bases.remove(parent);
        }
    }
    ensure!(bases.len() == 1, "expected one closest common checkpoint");
    Ok((*bases.first().context("missing merge base")?).clone())
}

struct Budget {
    batches: usize,
    bytes: usize,
}

impl Budget {
    // Recheck each signed interval, including history leading up to the
    // common base. Never consume a later, unpinned suffix of the session.
    fn span(
        &mut self,
        rows: &impl ReadableTable<&'static str, &'static [u8]>,
        dag: &Dag,
        child: &Snapshot,
        signer: &str,
        authorized: &mut impl FnMut(&Batch) -> bool,
    ) -> Result<Vec<(MergeBatch, u64)>> {
        let Some(end) = &child.through else {
            return Ok(Vec::new());
        };
        if let Some(proof) = super::exchange::received(rows, child)? {
            let mut result = Vec::new();
            for (b, signed) in proof.operations {
                self.batches = self.batches.checked_sub(1).context("merge history count")?;
                self.bytes = self
                    .bytes
                    .checked_sub(signed.header.len() + signed.frame.len())
                    .context("merge history bytes")?;
                ensure!(
                    b.author == signer && authorized(&b),
                    "unauthorized proof batch"
                );
                result.push((
                    MergeBatch {
                        operation: b.operation,
                        base_version: b.base_version,
                        frame: signed.frame,
                    },
                    b.steps,
                ));
            }
            return Ok(result);
        }
        let session = author::verify_through(rows, &child.doc, end, &child.classification)?;
        let [parent] = child.parents.as_slice() else {
            anyhow::bail!("ambiguous session checkpoint parent");
        };
        let (start, mut previous, mut version) = if session.initial_head == *parent {
            (0, None, session.initial_version)
        } else {
            let prior = dag[parent]
                .through
                .as_ref()
                .context("missing parent frontier")?;
            ensure!(
                prior.session == end.session && prior.sequence < end.sequence,
                "wrong parent frontier"
            );
            (
                prior.sequence + 1,
                Some(prior.operation.clone()),
                prior.version,
            )
        };
        let mut result = Vec::new();
        for sequence in start..=end.sequence {
            self.batches = self.batches.checked_sub(1).context("merge history count")?;
            let (b, signed) = author::read(rows, &session, &child.classification, sequence)?;
            self.bytes = self
                .bytes
                .checked_sub(signed.header.len() + signed.frame.len())
                .context("merge history bytes")?;
            ensure!(
                b.author == signer
                    && b.previous_batch == previous
                    && b.base_version == version
                    && authorized(&b),
                "unauthorized or discontinuous merge batch"
            );
            previous = Some(b.operation.clone());
            version = b.base_version + b.steps;
            result.push((
                MergeBatch {
                    operation: b.operation,
                    base_version: b.base_version,
                    frame: signed.frame,
                },
                b.steps,
            ));
        }
        ensure!(
            previous.as_ref() == Some(&end.operation) && version == end.version,
            "merge frontier mismatch"
        );
        Ok(result)
    }
}

fn branch(
    dag: &Dag,
    spans: &mut BTreeMap<String, Vec<(MergeBatch, u64)>>,
    base: &str,
    tip: MergeTip,
    seen: &mut BTreeSet<String>,
) -> Result<MergeBranch> {
    let mut at = tip.head.as_str();
    let mut path = Vec::new();
    while at != base {
        let [parent] = dag[at].parents.as_slice() else {
            anyhow::bail!("a nested join requires a recorded transform");
        };
        path.push(spans.remove(at).context("missing merge edge")?);
        at = parent;
    }
    let mut batches = Vec::new();
    let (mut count, mut bytes) = (0, 0);
    for span in path.into_iter().rev() {
        ensure!(!span.is_empty(), "missing signed step history");
        for (item, n) in span {
            count += n;
            bytes += item.frame.len();
            ensure!(
                batches.len() < 128 && count <= 1000 && bytes <= MAX_BYTES,
                "editor path budget"
            );
            ensure!(
                seen.insert(item.operation.clone()),
                "repeated branch operation"
            );
            batches.push(item);
        }
    }
    Ok(MergeBranch { tip, batches })
}

mod history;
pub use history::{DocumentHistory, RecordedRevision};

struct VerifiedPaths {
    heads: BTreeSet<String>,
    spans: BTreeMap<String, Vec<(MergeBatch, u64)>>,
}

fn authenticated(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    d: &Descriptor,
    dag: &Dag,
    owner: [u8; 32],
    mut authorized: impl FnMut(&Batch) -> bool,
) -> Result<VerifiedPaths> {
    let mut seed = NoteCheckpoints::new();
    let mut history = Vec::new();
    let mut spans = BTreeMap::new();
    let mut budget = Budget {
        batches: 512,
        bytes: 4 * MAX_BYTES,
    };
    let signer = hex::encode(owner);
    for s in dag.values() {
        let event = admitted(rows, d, s, owner)?;
        if let NoteOp::Create { content } = &event.op {
            seed.create_with_access(event.id, owner, content.clone(), scoped())?;
        }
        history.push(event);
        let span = budget.span(rows, dag, s, &signer, &mut authorized)?;
        spans.insert(s.head.clone(), span);
    }
    let notes = NoteCheckpoints::from_events_with_policies(history, seed.policies()?)?;
    let origin = hash(&d.origin)?;
    ensure!(
        notes.recorded_access(origin) == Some((owner, scoped()))
            && notes.may_read(origin, owner, &GroupRoles::none()),
        "unauthorized or invalid fork"
    );

    let heads = notes
        .heads(origin)?
        .into_iter()
        .map(|id| id.to_hex())
        .collect();
    Ok(VerifiedPaths { heads, spans })
}

impl DocumentLog {
    /// Read two ordered, incomparable pins and their unique merge base in one
    /// database view. The host supplies the namespace owner, trusted editor
    /// build and historical grants independently of the imported records.
    pub fn verified_divergence(
        &self,
        doc: &str,
        parents: [&str; 2],
        owner: [u8; 32],
        ceiling: &str,
        build: &str,
        authorized: impl FnMut(&Batch) -> bool,
    ) -> Result<Divergence> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, doc, ceiling)?;
        ensure!(d.editor.build == build, "editor build mismatch");
        let mut dag = Dag::new();
        let left = walk(&rows, doc, &d, parents[0], &mut dag)?;
        let right = walk(&rows, doc, &d, parents[1], &mut dag)?;
        ensure!(
            !left.contains(parents[1]) && !right.contains(parents[0]),
            "expected divergent pins"
        );

        let VerifiedPaths { heads, mut spans } = authenticated(&rows, &d, &dag, owner, authorized)?;
        ensure!(
            heads.len() == 2 && parents.iter().all(|id| heads.contains(*id)),
            "unauthorized or invalid fork"
        );

        let load = |head: &str| -> Result<MergeTip> {
            ensure!(
                dag[head].bytes <= MAX_BYTES as u64,
                "editor snapshot budget"
            );
            let (s, bytes) = self.read_snapshot(&tx, doc, Some(head), ceiling)?;
            let pm = serde_json::from_slice(&bytes)?;
            ensure!(snapshot_bytes(&pm)? == bytes, "noncanonical merge snapshot");
            Ok(MergeTip { head: s.head, pm })
        };
        let base = common(&dag, &left, &right)?;
        let mut seen = BTreeSet::new();
        Ok(Divergence {
            doc: doc.into(),
            mode: d.mode,
            base: load(&base)?,
            left: branch(&dag, &mut spans, &base, load(parents[0])?, &mut seen)?,
            right: branch(&dag, &mut spans, &base, load(parents[1])?, &mut seen)?,
        })
    }
}
