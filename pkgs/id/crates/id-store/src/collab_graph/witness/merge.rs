//! Signed, replayable admission of a resolved graph document fork (#32509).
use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use p2panda_core::SigningKey;
use redb::{ReadableDatabase as _, ReadableTable};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{NoteWitness, divergence::Divergence, slot};
use crate::collab_graph::{
    Batch, Descriptor, DocumentLog, MergeChange, RECORDS, Snapshot, close, get, graph, key,
    revision, snapshot_bytes,
};

/// The author selected one connected group of dependent steps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// Retain the first parent's changes to this region.
    Left,
    /// Retain the second parent's changes to this region.
    Right,
}

/// A decision on one exact conflict in the pinned review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolution {
    /// Graph conflict ID including the three review pins.
    pub conflict: String,
    /// Explicit branch selection.
    pub choice: Choice,
}

/// Reference to the signed catalog decision, committed by the note signer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeReceipt {
    /// Closest common signed note revision.
    pub base: String,
    /// Base, left and right catalog object IDs, in order.
    pub objects: [String; 3],
    /// GraphForks control event's ordered decisions.
    pub resolutions: Vec<Resolution>,
    /// Editor proof of the exact transformed steps.
    pub proof: String,
    /// Resulting catalog revision.
    pub target: String,
    /// Signed catalog record ID.
    pub catalog: String,
}

impl MergeReceipt {
    pub(super) fn check(&self, parents: &[String]) -> Result<()> {
        ensure!(
            parents.len() == 2
                && parents[0] != parents[1]
                && key(&self.base)
                && !parents.contains(&self.base),
            "invalid merge parents"
        );
        ensure!(
            self.objects.iter().all(|id| graph(id))
                && self.objects.iter().collect::<BTreeSet<_>>().len() == 3
                && !self.objects.contains(&self.target)
                && graph(&self.proof)
                && graph(&self.target)
                && graph(&self.catalog),
            "invalid merge catalog IDs"
        );
        let mut seen = BTreeSet::new();
        ensure!(
            self.resolutions.len() <= 1000
                && self
                    .resolutions
                    .iter()
                    .all(|r| graph(&r.conflict) && seen.insert(&r.conflict)),
            "invalid merge resolutions"
        );
        Ok(())
    }
}

// The namespace root and the merge must be signed by the same actor as
// the talk-page entry. Neither the catalog nor a stored key grants access.
pub(in crate::collab_graph) fn authenticated_receipt(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    d: &Descriptor,
    s: &Snapshot,
    actor: [u8; 32],
) -> Result<MergeReceipt> {
    let origin = revision(rows, &s.doc, &d.origin, d)?;
    super::admitted(rows, d, &origin, actor)?;
    super::admitted(rows, d, s, actor)?;
    let signed: NoteWitness =
        get(rows, &slot(&s.doc, &s.head))?.context("missing merge witness")?;
    signed.merge.context("expected a reviewed merge")
}

/// Output from the trusted editor replaying a signed catalog resolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedMerge {
    /// Exact signed record and the proof recomputed from the step paths.
    pub receipt: MergeReceipt,
    /// Complete folded document.
    pub pm: Value,
}

impl NoteWitness {
    /// Bind a reviewed resolution and both ordered note parents. Signing
    /// grants no write. Admission reruns the editor under the writer lock.
    pub fn merge(
        signer: &SigningKey,
        d: &Descriptor,
        parents: &[String; 2],
        review: &ReviewedMerge,
    ) -> Result<Self> {
        d.id()?;
        Self::sign(
            signer,
            d,
            parents,
            None,
            &review.pm,
            None,
            Some(review.receipt.clone()),
        )
    }
}

/// The host pins the owner and editor independently of the request. It must
/// check the viewer's read grant and the live merge grant at admission.
pub struct MergeAuthority<'a> {
    /// Namespace service's pinned verification key.
    pub owner: [u8; 32],
    /// Maximum authorized classification.
    pub ceiling: &'a str,
    /// Trusted ProseMirror build.
    pub build: &'a str,
}

impl DocumentLog {
    fn replay_merge(
        &self,
        saved: &Snapshot,
        bytes: &[u8],
        witness: &NoteWitness,
        auth: &MergeAuthority<'_>,
        authorized: impl FnMut(&Batch) -> bool,
        replay: impl FnOnce(&Divergence, &str) -> Result<ReviewedMerge>,
    ) -> Result<ReviewedMerge> {
        let receipt = witness
            .merge
            .as_ref()
            .context("expected a reviewed merge")?;
        receipt.check(&saved.parents)?;
        let path = self.verified_divergence(
            &saved.doc,
            [&saved.parents[0], &saved.parents[1]],
            auth.owner,
            auth.ceiling,
            auth.build,
            authorized,
        )?;
        ensure!(path.base.head == receipt.base, "stale merge base");
        // Give the host only the receipt ID and fresh authenticated paths.
        // It must retrieve and verify the signed catalog record independently.
        let actual = replay(&path, &receipt.catalog)?;
        ensure!(
            actual.receipt == *receipt && snapshot_bytes(&actual.pm)? == bytes,
            "merge proof or fold mismatch"
        );
        Ok(actual)
    }

    /// Save the signed result if the ordered pair still describes the whole
    /// current fork. The replay callback must recheck live authority, verify
    /// the catalog signer, receipt and actor, and recompute the editor proof.
    /// It must never write to this store.
    pub fn save_verified_merge(
        &self,
        d: &Descriptor,
        parents: &[String; 2],
        pm: &Value,
        witness: &NoteWitness,
        auth: &MergeAuthority<'_>,
        change: MergeChange<'_>,
        authorized: impl FnMut(&Batch) -> bool,
        replay: impl FnOnce(&Divergence, &str) -> Result<ReviewedMerge>,
    ) -> Result<Snapshot> {
        ensure!(
            change.signer.verifying_key().as_bytes() == &auth.owner,
            "wrong merge signer"
        );
        witness.validate(d, pm, parents, None, auth.owner)?;
        ensure!(witness.merge.is_some(), "missing merge receipt");
        self.save(
            &d.id()?,
            &witness.head(),
            parents,
            None,
            pm,
            None,
            |rows, stored, s, bytes| {
                ensure!(stored == d, "unexpected merge descriptor");
                // save holds redb's exclusive writer. This read sees the committed
                // state immediately preceding the tentative head movement.
                let before = self.db.begin_read()?;
                let prior = before.open_table(RECORDS)?;
                let heads: BTreeSet<String> =
                    get(&prior, &format!("{}/heads", s.doc))?.context("missing merge heads")?;
                let previous: Option<NoteWitness> = get(&prior, &slot(&s.doc, &s.head))?;
                let retry = previous.is_some();
                let current = match previous {
                    None => heads == parents.iter().cloned().collect(),
                    Some(w) => &w == witness && heads == BTreeSet::from([s.head.clone()]),
                };
                ensure!(current, "merge parent set changed");
                self.replay_merge(s, bytes, witness, auth, authorized, replay)?;
                self.admit(rows, d, s, witness, auth.owner)?;
                close::merge::append(rows, d, s, change, retry)
            },
        )
    }

    /// Cold verification of a recorded merge. Historical pins remain
    /// inspectable after a subsequent edit moves the document's head.
    pub fn verified_merge(
        &self,
        doc: &str,
        head: &str,
        auth: &MergeAuthority<'_>,
        authorized: impl FnMut(&Batch) -> bool,
        replay: impl FnOnce(&Divergence, &str) -> Result<ReviewedMerge>,
    ) -> Result<ReviewedMerge> {
        let (s, bytes) = self.verified_snapshot(doc, Some(head), auth.owner, auth.ceiling)?;
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let w: NoteWitness = get(&rows, &slot(doc, head))?.context("missing merge witness")?;
        ensure!(w.head() == head, "merge witness changed");
        close::merge::verify(&rows, &s, auth.owner)?;
        self.replay_merge(&s, &bytes, &w, auth, authorized, replay)
    }
}
