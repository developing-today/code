//! Owner-signed merge entries in the same per-document chain as sessions.
use anyhow::{Context as _, Result, ensure};
use ed25519_dalek::SigningKey;
use id_core::id_shape::ContentId;
use redb::ReadableTable;

use super::{
    ChangeKind, ChangelogEntry, Checkpoint, EntryDraft, EntryRef, MAX_INDEX, PROFILE, SignedEntry,
    descriptor, history, key, object_id, store_entry,
};
use crate::collab_graph::{Descriptor, Rows, Snapshot, revision, witness};

/// The note owner signs at the exact changelog position they reviewed.
#[derive(Clone, Copy)]
pub struct MergeChange<'a> {
    /// Key independently matched to the authenticated namespace owner.
    pub signer: &'a SigningKey,
    /// Authored and received time in Unix milliseconds.
    pub merged_at: u64,
    /// Last verified entry, or None for the first change.
    pub expected_head: Option<Checkpoint>,
}

fn entry_key(doc: &str, head: &str, seq: u64) -> String {
    format!("{doc}/changelog/{seq:016x}/merge-{head}")
}

fn content(hash: &str) -> Result<EntryRef> {
    ensure!(key(hash), "invalid merge revision");
    Ok(EntryRef::Content(ContentId::new(
        PROFILE,
        hex::decode(hash)?.as_slice().try_into()?,
    )))
}

fn refs(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    d: &Descriptor,
    saved: &Snapshot,
    signer: [u8; 32],
) -> Result<Vec<EntryRef>> {
    let receipt = witness::merge::authenticated_receipt(rows, d, saved, signer)?;
    let mut refs = vec![
        content(&saved.head)?,
        content(&saved.parents[0])?,
        content(&saved.parents[1])?,
        content(&receipt.base)?,
    ];
    for id in [receipt.catalog, receipt.proof, receipt.target] {
        refs.push(content(
            id.strip_prefix(crate::collab_graph::GRAPH)
                .context("invalid merge ID")?,
        )?);
    }
    Ok(refs)
}

pub(super) fn check(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    classification: &str,
    head: &str,
    name: &str,
    entry: &ChangelogEntry,
) -> Result<()> {
    let signed = entry.signed();
    let d = descriptor(rows, doc, classification)?;
    let saved = revision(rows, doc, head, &d)?;
    ensure!(
        name == entry_key(doc, head, signed.seq())
            && signed.kind() == ChangeKind::Merge
            && signed.authored_at() == entry.received_at()
            && signed.authored_at() <= MAX_INDEX
            && signed.summary_hash().is_none()
            && signed.refs() == refs(rows, &d, &saved, *signed.actor())?,
        "merge commitment mismatch"
    );
    Ok(())
}

fn find<'a>(entries: &'a [ChangelogEntry], saved: &Snapshot) -> Result<Option<&'a ChangelogEntry>> {
    let id = content(&saved.head)?;
    Ok(entries.iter().find(|entry| {
        entry.signed().kind() == ChangeKind::Merge && entry.signed().refs().first() == Some(&id)
    }))
}

/// Check once for the whole private history, in the caller's read view.
pub(in crate::collab_graph) fn positions(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    d: &Descriptor,
    owner: [u8; 32],
) -> Result<std::collections::BTreeMap<String, Checkpoint>> {
    let mut result = std::collections::BTreeMap::new();
    let past = history(rows, &d.id()?, &d.classification, None)?;
    for entry in past.entries {
        let signed = entry.signed();
        if signed.kind() != ChangeKind::Merge {
            continue;
        }
        let Some(EntryRef::Content(id)) = signed.refs().first() else {
            anyhow::bail!("missing merge reference");
        };
        ensure!(signed.actor() == &owner, "unexpected merge actor");
        ensure!(
            result
                .insert(hex::encode(id.digest()), entry.checkpoint()?)
                .is_none(),
            "repeated merge reference"
        );
    }
    Ok(result)
}

pub(in crate::collab_graph) fn verify(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    saved: &Snapshot,
    owner: [u8; 32],
) -> Result<()> {
    let past = history(rows, &saved.doc, &saved.classification, None)?;
    let entry = find(&past.entries, saved)?.context("missing signed merge entry")?;
    ensure!(entry.signed().actor() == &owner, "unexpected merge actor");
    Ok(())
}

pub(in crate::collab_graph) fn append(
    rows: &mut Rows<'_>,
    d: &Descriptor,
    saved: &Snapshot,
    change: MergeChange<'_>,
    retry: bool,
) -> Result<()> {
    let past = history(rows, &saved.doc, &d.classification, None)?;
    ensure!(change.merged_at <= MAX_INDEX, "invalid merge time");
    if let Some(prior) = find(&past.entries, saved)? {
        let position = usize::try_from(prior.signed().seq())?;
        let previous = position
            .checked_sub(1)
            .map(|i| past.entries[i].checkpoint())
            .transpose()?;
        ensure!(
            retry
                && prior.signed().authored_at() == change.merged_at
                && (change.expected_head == previous || change.expected_head == past.head),
            "conflicting merge retry"
        );
        return Ok(());
    }
    ensure!(
        !retry && past.head == change.expected_head,
        "stale merge changelog head"
    );
    let draft = match past.entries.last() {
        Some(previous) => EntryDraft::after(previous, ChangeKind::Merge, change.merged_at)?,
        None => EntryDraft::genesis(object_id(&saved.doc)?, ChangeKind::Merge, change.merged_at),
    };
    let links = refs(rows, d, saved, *change.signer.verifying_key().as_bytes())?;
    let entry = SignedEntry::sign(draft.with_refs(links), change.signer)?.receive(change.merged_at);
    let name = entry_key(&saved.doc, &saved.head, entry.signed().seq());
    store_entry(rows, &saved.doc, &name, past.head, &entry)
}
