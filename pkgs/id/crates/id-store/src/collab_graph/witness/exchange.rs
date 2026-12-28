//! Bounded checkpoint proof exchange for private offline forks (#32509).
//! A received proof never occupies a live session or author-log position.
use anyhow::{Context as _, Result, ensure};
use redb::{ReadableDatabase as _, ReadableTable};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{NoteWitness, admitted, divergence::MergeBatch, merge::MergeAuthority, slot};
use crate::collab_graph::{
    Batch, Descriptor, DocumentLog, RECORDS, Rows, Session, SignedBatch, Snapshot, Through, author,
    descriptor, get, put, revision, snapshot_bytes,
};

const FORMAT: &str = "id.collab.fork-proof/v1";
const MAX_PROOF: usize = 8 * 1024 * 1024;
const MAX_EDITOR: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    schema: String,
    doc: String,
    parent: String,
    through: Through,
    witness: NoteWitness,
    operations: Vec<SignedBatch>,
    pm: Value,
}

/// Two signed headers occupy a single position in the author's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorCollision {
    /// Ed25519 author key.
    pub author: String,
    /// Contested position, even when both peers have the same height.
    pub sequence: u64,
    /// Operation in this replica's live log.
    pub local: String,
    /// Conflicting operation retained in the checkpoint proof.
    pub received: String,
}

/// Result at the exact exchange commit. A fork has no preferred tip.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "inspect the signed heads and author collisions before continuing"]
pub enum ForkSync {
    /// An unambiguous head, including an idempotent delivery.
    Single {
        /// The only current tip.
        head: String,
        /// Any divergent author positions in this proof.
        collisions: Vec<AuthorCollision>,
    },
    /// An explicit merge is required. The order here is lexical only.
    Divergent {
        /// All current signed tips.
        heads: Vec<String>,
        /// The positions a height-only author-log sync cannot reconcile.
        collisions: Vec<AuthorCollision>,
    },
}

fn proof_key(doc: &str, head: &str) -> String {
    format!("{doc}/fork-proof/{head}")
}

// Full, independently verifiable session beginning at the signed parent.
// Require the preceding author position, when present, in the local log.
// Never infer missing operations from an imported height.
fn checked(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    s: &Snapshot,
    operations: &[SignedBatch],
) -> Result<(Session, Vec<Batch>)> {
    let [parent] = s.parents.as_slice() else {
        anyhow::bail!("expected one proof parent")
    };
    let end = s.through.as_ref().context("missing proof frontier")?;
    ensure!((1..=128).contains(&operations.len()), "offline batch count");
    let (opening, first, _) = operations[0].checked()?;
    ensure!(
        opening.doc == s.doc && &opening.initial_head == parent && opening.session == end.session,
        "foreign proof opening"
    );
    if first.author_sequence > 0 {
        let anchor = format!(
            "{}/author/{}/{}",
            s.doc,
            first.author,
            first.author_sequence - 1
        );
        ensure!(
            get::<String>(rows, &anchor)? == first.backlink,
            "missing proof author anchor"
        );
    }
    let mut prior = None;
    let mut link = first.backlink;
    let mut version = opening.initial_version;
    let mut batches = Vec::new();
    let (mut bytes, mut count) = (0, 0);
    for (i, signed) in operations.iter().enumerate() {
        let (session, batch, _) = signed.checked()?;
        bytes += signed.frame.len();
        count += batch.steps;
        ensure!(bytes <= MAX_EDITOR && count <= 1000, "offline path budget");
        let sequence = u64::try_from(i)?;
        ensure!(
            session == opening
                && batch.classification == s.classification
                && batch.author == first.author
                && batch.author_sequence == first.author_sequence + sequence
                && batch.backlink == link
                && batch.sequence == sequence
                && batch.previous_batch == prior
                && batch.base_version == version,
            "discontinuous proof"
        );
        link = Some(batch.operation.clone());
        prior = link.clone();
        version += batch.steps;
        batches.push(batch);
    }
    ensure!(
        batches.last().is_some_and(|b| &b.through() == end),
        "proof tip mismatch"
    );
    Ok((opening, batches))
}

pub(in crate::collab_graph) struct Received {
    pub opening: Session,
    pub operations: Vec<(Batch, SignedBatch)>,
}

pub(in crate::collab_graph) fn received(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    s: &Snapshot,
) -> Result<Option<Received>> {
    let k = proof_key(&s.doc, &s.head);
    let Some(row) = rows.get(k.as_str())? else {
        return Ok(None);
    };
    ensure!(row.value().len() <= MAX_PROOF, "oversize stored proof");
    let operations: Vec<SignedBatch> = get(rows, &k)?.context("missing proof")?;
    let (opening, batches) = checked(rows, s, &operations)?;
    Ok(Some(Received {
        opening,
        operations: batches.into_iter().zip(operations).collect(),
    }))
}

pub(in crate::collab_graph) fn stage(
    rows: &mut Rows<'_>,
    s: &Snapshot,
    operations: &[SignedBatch],
) -> Result<()> {
    checked(rows, s, operations)?;
    let k = proof_key(&s.doc, &s.head);
    if let Some(existing) = received(rows, s)? {
        ensure!(
            existing
                .operations
                .iter()
                .map(|(_, signed)| signed)
                .eq(operations),
            "conflicting stored proof"
        );
    } else if rows
        .get(format!("{}/revision/{}", s.doc, s.head).as_str())?
        .is_none()
    {
        put(rows, &k, &operations)?;
    }
    Ok(())
}

impl DocumentLog {
    /// Export a complete one-session proof for an authorized recipient.
    /// The host checks the viewer and transport. This carries private bytes.
    pub fn fork_proof(
        &self,
        doc: &str,
        head: &str,
        auth: &MergeAuthority<'_>,
        mut authorized: impl FnMut(&Batch) -> bool,
    ) -> Result<Vec<u8>> {
        let (s, bytes) = self.verified_snapshot(doc, Some(head), auth.owner, auth.ceiling)?;
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, doc, auth.ceiling)?;
        ensure!(
            d.editor.build == auth.build && bytes.len() <= MAX_EDITOR,
            "offline editor"
        );
        let through = s.through.clone().context("missing proof frontier")?;
        ensure!(through.sequence < 128, "partial session unsupported");
        let operations = if let Some(proof) = received(&rows, &s)? {
            proof
                .operations
                .into_iter()
                .map(|(_, signed)| signed)
                .collect::<Vec<_>>()
        } else {
            let opening = author::verify_through(&rows, doc, &through, &d.classification)?;
            let mut result = Vec::new();
            let mut total = 0;
            for i in 0..=through.sequence {
                let (_, op) = author::read(&rows, &opening, &d.classification, i)?;
                total += op.frame.len() + op.header.len();
                ensure!(total <= MAX_PROOF, "proof transport budget");
                result.push(op);
            }
            result
        };
        let (_, batches) = checked(&rows, &s, &operations)?;
        ensure!(batches.iter().all(&mut authorized), "offline read refused");
        let witness = get(&rows, &slot(doc, head))?.context("missing proof witness")?;
        let proof = Proof {
            schema: FORMAT.into(),
            doc: doc.into(),
            parent: s.parents[0].clone(),
            through,
            witness,
            operations,
            pm: serde_json::from_slice(&bytes)?,
        };
        let body = serde_json::to_vec(&proof)?;
        ensure!(body.len() <= MAX_PROOF, "proof transport budget");
        Ok(body)
    }

    /// Exchange the signed checkpoint independently of height-based LogSync.
    /// The host authenticates the sender, checks the viewer and reruns its
    /// pinned editor from the signed parent, all before head movement commits.
    pub fn sync_fork_proof(
        &self,
        doc: &str,
        body: &[u8],
        auth: &MergeAuthority<'_>,
        mut authorized: impl FnMut(&Batch) -> bool,
        fold: impl FnOnce(&Descriptor, &Value, &[MergeBatch]) -> Result<Value>,
    ) -> Result<ForkSync> {
        ensure!(body.len() <= MAX_PROOF, "proof transport budget");
        let p: Proof = serde_json::from_slice(body)?;
        ensure!(
            p.schema == FORMAT && p.doc == doc && serde_json::to_vec(&p)? == body,
            "noncanonical or foreign proof"
        );
        let d = self.descriptor(doc, auth.ceiling)?;
        ensure!(
            d.editor.build == auth.build && snapshot_bytes(&p.pm)?.len() <= MAX_EDITOR,
            "offline editor"
        );
        let parents = [p.parent.clone()];
        p.witness
            .validate(&d, &p.pm, &parents, Some(&p.through), auth.owner)?;
        let mut result = None;
        self.save_with_proof(
            doc,
            &p.witness.head(),
            &parents,
            Some(p.through),
            &p.pm,
            None,
            Some(&p.operations),
            |rows, stored, s, bytes| {
                ensure!(stored == &d, "offline descriptor changed");
                let (parent, base) =
                    self.verified_snapshot(doc, Some(&p.parent), auth.owner, auth.ceiling)?;
                ensure!(parent.bytes <= MAX_EDITOR as u64, "offline parent budget");
                let (_, batches) = checked(rows, s, &p.operations)?;
                let mut collisions = Vec::new();
                let mut edits = Vec::new();
                for (b, signed) in batches.into_iter().zip(&p.operations) {
                    ensure!(
                        b.author == hex::encode(auth.owner) && authorized(&b),
                        "offline batch unauthorized"
                    );
                    let key = format!("{doc}/author/{}/{}", b.author, b.author_sequence);
                    if let Some(local) = get::<String>(rows, &key)? {
                        if local != b.operation {
                            collisions.push(AuthorCollision {
                                author: b.author,
                                sequence: b.author_sequence,
                                local,
                                received: b.operation.clone(),
                            });
                        }
                    }
                    edits.push(MergeBatch {
                        operation: b.operation,
                        base_version: b.base_version,
                        frame: signed.frame.clone(),
                    });
                }
                let actual = fold(&d, &serde_json::from_slice(&base)?, &edits)?;
                ensure!(
                    snapshot_bytes(&actual)? == bytes,
                    "offline editor fold mismatch"
                );
                self.admit(rows, &d, s, &p.witness, auth.owner)?;
                let heads: Vec<String> =
                    get(rows, &format!("{doc}/heads"))?.context("missing heads")?;
                ensure!(
                    !heads.is_empty() && heads.len() <= 256,
                    "offline head count"
                );
                for head in &heads {
                    let tip = revision(rows, doc, head, &d)?;
                    admitted(rows, &d, &tip, auth.owner)?;
                }
                result = Some(if let [head] = heads.as_slice() {
                    ForkSync::Single {
                        head: head.clone(),
                        collisions,
                    }
                } else {
                    ForkSync::Divergent { heads, collisions }
                });
                Ok(())
            },
        )?;
        result.context("missing fork sync outcome")
    }
}
