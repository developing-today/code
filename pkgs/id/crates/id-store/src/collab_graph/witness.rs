//! Authenticated checkpoints for the private graph document collection.
//!
//! The namespace service supplies the pinned owner key independently of the
//! imported bytes. Only that key can seal a projection. The editor host verifies
//! the authorized fold inside the save transaction. Raw projections elsewhere
//! in this database do not by themselves confer admission to this collection.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use p2panda_core::{Hash, SigningKey};
use redb::{ReadableDatabase as _, ReadableTable};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Descriptor, DocumentLog, GRAPH, RECORDS, Rows, Session, Snapshot, Through, author, descriptor,
    get, key, put, revision, snapshot_bytes,
};
use crate::chain::{self, ChainExt};
use crate::documents::DocumentRef;
use crate::note_checkpoints::{GroupRoles, NoteCheckpoints};
use crate::notes::{AppliedNote, CREATE_KIND, NoteAccess, NoteOp, REVISE_KIND};

pub mod divergence;
pub mod exchange;
pub mod merge;
use merge::MergeReceipt;

fn hash(id: &str) -> Result<Hash> {
    ensure!(key(id), "invalid note operation ID");
    Ok(Hash::from_bytes(hex::decode(id)?.as_slice().try_into()?))
}

fn scoped() -> NoteAccess {
    NoteAccess::Scoped(Vec::new())
}

// A signed note.create cannot contain its own ID. Bind every other descriptor
// field at creation. A revision additionally names that origin in its NoteOp.
fn binding(
    d: &Descriptor,
    nonce: Option<[u8; 32]>,
    through: Option<&Through>,
    parents: &[String],
    merge: Option<&MergeReceipt>,
) -> Result<Vec<u8>> {
    ensure!(
        d.owner.kind == "namespace",
        "expected a private namespace collection"
    );
    if let Some(receipt) = merge {
        ensure!(
            nonce.is_none() && through.is_none(),
            "invalid merge frontier"
        );
        receipt.check(parents)?;
        return Ok(serde_json::to_vec(&(
            "id.collab.note.merge/v1",
            d,
            scoped(),
            receipt,
        ))?);
    }
    Ok(serde_json::to_vec(&(
        "id.collab.note/v1",
        &d.schema,
        &d.owner,
        &d.mode,
        &d.editor,
        &d.classification,
        nonce,
        through,
        scoped(),
    ))?)
}

fn extension(d: &Descriptor, parents: &[String], content: DocumentRef) -> Result<ChainExt> {
    let after = parents
        .iter()
        .map(|p| hash(p))
        .collect::<Result<Vec<_>>>()?;
    let (kind, note) = if parents.is_empty() {
        (CREATE_KIND, NoteOp::Create { content })
    } else {
        (
            REVISE_KIND,
            NoteOp::Revise {
                note: hash(&d.origin)?,
                content,
                parents: after.clone(),
                proposal: None,
            },
        )
    };
    Ok(ChainExt {
        kind: kind.into(),
        group: None,
        after,
        note: Some(note),
        tag: None,
        document: None,
        removes: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    })
}

/// Signed private note operation. The canonical header commits both to the PM
/// blob in NoteOp and to the exact descriptor, access and frontier in its body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteWitness {
    #[serde(with = "serde_bytes")]
    header: Vec<u8>,
    nonce: Option<[u8; 32]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    merge: Option<MergeReceipt>,
}

impl NoteWitness {
    /// Issue an independent note with a fresh caller-supplied nonce, replacing
    /// the template's placeholder origin with the actual note.create ID.
    pub fn create(
        signer: &SigningKey,
        template: &Descriptor,
        pm: &Value,
        nonce: [u8; 32],
    ) -> Result<(Descriptor, Self)> {
        let witness = Self::sign(signer, template, &[], None, pm, Some(nonce), None)?;
        let mut d = template.clone();
        d.origin = witness.head();
        d.id()?;
        Ok((d, witness))
    }

    /// Seal the ordered parent set and inclusive signed batch frontier.
    pub fn revise(
        signer: &SigningKey,
        d: &Descriptor,
        parents: Vec<String>,
        through: Option<Through>,
        pm: &Value,
    ) -> Result<Self> {
        d.id()?;
        ensure!(!parents.is_empty(), "missing revision parents");
        Self::sign(signer, d, &parents, through.as_ref(), pm, None, None)
    }

    fn sign(
        signer: &SigningKey,
        d: &Descriptor,
        parents: &[String],
        through: Option<&Through>,
        pm: &Value,
        nonce: Option<[u8; 32]>,
        merge: Option<MergeReceipt>,
    ) -> Result<Self> {
        let content = DocumentRef::for_bytes("application/json", &snapshot_bytes(pm)?)?;
        let body = binding(d, nonce, through, parents, merge.as_ref())?;
        // These are independent graph operations, outside the node range-sync
        // author log. The note DAG records causality in both parents and after.
        let event = chain::sign(
            signer,
            0,
            None,
            Some(&body),
            extension(d, parents, content)?,
        )?;
        Ok(Self {
            header: event.bytes,
            nonce,
            merge,
        })
    }

    /// Operation ID including the signature.
    #[must_use]
    pub fn head(&self) -> String {
        hex::encode(Hash::digest(&self.header).as_bytes())
    }

    /// Strictly verify the header before returning the signer. This does not
    /// grant that signer authority over the namespace.
    pub fn author(&self) -> Result<[u8; 32]> {
        Ok(*chain::decode(&self.header)?.header.verifying_key.as_bytes())
    }

    /// Authenticate the proposed projection before asking the host to save it.
    pub fn validate(
        &self,
        d: &Descriptor,
        pm: &Value,
        parents: &[String],
        through: Option<&Through>,
        owner: [u8; 32],
    ) -> Result<()> {
        d.id()?;
        let content = DocumentRef::for_bytes("application/json", &snapshot_bytes(pm)?)?;
        self.check(d, parents, through, content, owner)?;
        Ok(())
    }

    fn check(
        &self,
        d: &Descriptor,
        parents: &[String],
        through: Option<&Through>,
        content: DocumentRef,
        owner: [u8; 32],
    ) -> Result<AppliedNote> {
        let event = chain::decode(&self.header)?;
        let header = event.header;
        let body = binding(d, self.nonce, through, parents, self.merge.as_ref())?;
        let create = parents.is_empty();
        ensure!(
            *header.verifying_key.as_bytes() == owner
                && header.seq_num == 0
                && header.backlink.is_none()
                && header.payload_hash == Some(Hash::digest(&body))
                && header.payload_size == u32::try_from(body.len())?
                && create == self.nonce.is_some()
                && create == (event.id == hash(&d.origin)?)
                && (!create || through.is_none())
                && header.extensions == extension(d, parents, content)?,
            "unauthorized note or signed projection mismatch"
        );
        Ok(AppliedNote {
            id: event.id,
            author: owner,
            op: header.extensions.note.context("missing note")?,
        })
    }
}

fn slot(doc: &str, head: &str) -> String {
    format!("{doc}/admitted/{head}")
}

fn admitted(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    d: &Descriptor,
    s: &Snapshot,
    owner: [u8; 32],
) -> Result<AppliedNote> {
    let signed: NoteWitness =
        get(rows, &slot(&s.doc, &s.head))?.context("checkpoint has no verified note witness")?;
    let content = DocumentRef {
        media_type: "application/json".into(),
        content: hash(s.snapshot.strip_prefix(GRAPH).context("bad content ID")?)?,
        size: s.bytes,
    };
    let event = signed.check(d, &s.parents, s.through.as_ref(), content, owner)?;
    ensure!(event.id == hash(&s.head)?, "note ID mismatch");
    Ok(event)
}

impl DocumentLog {
    /// Detect a witnessed collection before choosing a replay or opening path.
    /// This is a downgrade guard only. It grants no access. A positive result
    /// still requires a trusted namespace key and `verified_snapshot`.
    pub fn has_note_witness(&self, doc: &str, ceiling: &str) -> Result<bool> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, doc, ceiling)?;
        let origin = revision(&rows, doc, &d.origin, &d)?;
        let Some(signed) = get::<NoteWitness>(&rows, &slot(doc, &d.origin))? else {
            // A partial restore can lose the creation witness while retaining
            // admitted descendants. Never treat that as an unsigned import.
            let prefix = format!("{doc}/admitted/");
            if let Some(item) = rows.range(prefix.as_str()..)?.next() {
                ensure!(
                    !item?.0.value().starts_with(&prefix),
                    "missing origin witness"
                );
            }
            return Ok(false);
        };
        admitted(&rows, &d, &origin, signed.author()?)?;
        Ok(true)
    }

    /// Check an exact cached checkpoint against an already authenticated,
    /// replayed session without loading historical blobs or granting access.
    /// The caller pins the same owner used when opening the live session.
    /// This is not an opening or a substitute for `verified_snapshot`.
    /// The opening point has no frontier in this session even when the
    /// signed revision includes operations from a previous session.
    pub fn resume_checkpoint(
        &self,
        session: &Session,
        ceiling: &str,
        cached: &Snapshot,
        owner: Option<[u8; 32]>,
    ) -> Result<Option<Through>> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, &session.doc, ceiling)?;
        let s = revision(&rows, &session.doc, &cached.head, &d)?;
        ensure!(s == *cached, "checkpoint mismatch");
        if let Some(key) = owner {
            admitted(&rows, &d, &s, key)?;
        }
        if s.head == session.initial_head {
            return Ok(None);
        }
        let through = s.through.context("missing checkpoint frontier")?;
        ensure!(
            through.session == session.session
                && author::verify_through(&rows, &s.doc, &through, &d.classification)? == *session,
            "checkpoint outside session"
        );
        Ok(Some(through))
    }

    /// Save the witness and its exact projection atomically. The caller pins the
    /// namespace authority and rechecks the live grant and complete PM fold in
    /// `verify`, including on retry. The callback must not write to this store.
    pub fn save_verified(
        &self,
        d: &Descriptor,
        parents: &[String],
        through: Option<Through>,
        pm: &Value,
        witness: &NoteWitness,
        owner: [u8; 32],
        verify: impl FnOnce(&Descriptor, &Snapshot, &[u8]) -> Result<()>,
    ) -> Result<Snapshot> {
        ensure!(witness.merge.is_none(), "use verified merge admission");
        witness.validate(d, pm, parents, through.as_ref(), owner)?;
        self.save(
            &d.id()?,
            &witness.head(),
            parents,
            through,
            pm,
            parents.is_empty().then_some(d),
            |rows, stored, s, bytes| {
                ensure!(stored == d, "unexpected document descriptor");
                self.admit(rows, d, s, witness, owner)?;
                verify(d, s, bytes)
            },
        )
    }

    /// Admit an already stored projection only after the same host checks as a
    /// new save. An import without this step remains unavailable to the CLI.
    pub fn attest(
        &self,
        doc: &str,
        witness: &NoteWitness,
        owner: [u8; 32],
        verify: impl FnOnce(&Descriptor, &Snapshot, &[u8]) -> Result<()>,
    ) -> Result<()> {
        ensure!(witness.merge.is_none(), "use verified merge admission");
        let tx = self.db.begin_write()?;
        let mut rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, doc, "private")?;
        let (s, bytes) = self.snapshot(doc, &witness.head(), &d.classification)?;
        self.admit(&mut rows, &d, &s, witness, owner)?;
        verify(&d, &s, &bytes)?;
        drop(rows);
        tx.commit()?;
        Ok(())
    }

    fn admit(
        &self,
        rows: &mut Rows<'_>,
        d: &Descriptor,
        s: &Snapshot,
        witness: &NoteWitness,
        owner: [u8; 32],
    ) -> Result<()> {
        let k = slot(&s.doc, &s.head);
        if let Some(existing) = get::<NoteWitness>(rows, &k)? {
            ensure!(&existing == witness, "conflicting note witness");
        } else {
            put(rows, &k, witness)?;
        }
        self.authenticate(rows, d, s, owner)
    }

    /// Read a single authorized checkpoint. The caller supplies a trusted
    /// namespace owner's key, never a key learned from this document.
    pub fn verified_snapshot(
        &self,
        doc: &str,
        pin: Option<&str>,
        owner: [u8; 32],
        ceiling: &str,
    ) -> Result<(Snapshot, Vec<u8>)> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, doc, ceiling)?;
        let (s, bytes) = self.read_snapshot(&tx, doc, pin, ceiling)?;
        self.authenticate(&rows, &d, &s, owner)?;
        Ok((s, bytes))
    }

    fn authenticate(
        &self,
        rows: &impl ReadableTable<&'static str, &'static [u8]>,
        d: &Descriptor,
        target: &Snapshot,
        owner: [u8; 32],
    ) -> Result<()> {
        // Walk commitments, not historical blobs. Rebuild the scoped policy
        // from the signed origin and replay each unique ancestor exactly once.
        let mut pending = vec![target.clone()];
        let mut seen = BTreeSet::new();
        let mut sessions = BTreeMap::new();
        let signer = hex::encode(owner);
        let mut notes = NoteCheckpoints::new();
        let mut history = Vec::new();
        let mut last = None;
        while let Some(s) = pending.pop() {
            if !seen.insert(s.head.clone()) {
                continue;
            }
            let event = admitted(rows, d, &s, owner)?;
            if let Some(proof) = exchange::received(rows, &s)? {
                ensure!(
                    proof.operations.iter().all(|(b, _)| b.author == signer),
                    "ungranted author in offline proof"
                );
            } else if let Some(through) = &s.through {
                let opening = author::verify_through(rows, &s.doc, through, &d.classification)?;
                // Even a correctly signed owner's checkpoint cannot import a
                // foreign author's edits into this owner-only collection. An
                // earlier pin is independent of any subsequent submissions.
                if !sessions.contains_key(&opening.session) {
                    let foreign = self
                        .batches(&opening, &d.classification)?
                        .into_iter()
                        .find(|(batch, _)| batch.author != signer)
                        .map(|(batch, _)| batch.sequence);
                    sessions.insert(opening.session.clone(), foreign);
                }
                ensure!(
                    sessions[&opening.session].is_none_or(|seq| through.sequence < seq),
                    "ungranted author in checkpoint prefix"
                );
            }
            for parent in &s.parents {
                pending.push(revision(rows, &s.doc, parent, d)?);
            }
            match &event.op {
                NoteOp::Create { content } => {
                    notes.create_with_access(event.id, owner, content.clone(), scoped())?;
                }
                NoteOp::Revise {
                    content, parents, ..
                } if s.head == target.head => {
                    last = Some((event.id, content.clone(), parents.clone()));
                }
                _ => history.push(event),
            }
        }
        let origin = hash(&d.origin)?;
        let groups = GroupRoles::none();
        if let Some((id, content, parents)) = last {
            history.extend_from_slice(notes.events());
            notes = NoteCheckpoints::from_events_with_policies(history, notes.policies()?)?;
            notes.checkpoint_checked(origin, id, owner, content, parents, &groups)?;
        }
        ensure!(
            notes.recorded_access(origin) == Some((owner, scoped()))
                && notes.may_read(origin, owner, &groups),
            "note read refused"
        );
        Ok(())
    }
}
