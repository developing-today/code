//! Private access records on the same signed chain as document sessions.
use anyhow::{Context as _, Result, ensure};
use cbor_core::{DecodeOptions, Strictness, Value};
use ed25519_dalek::SigningKey;
use id_core::graph::delegation::{GrantV2, REVOCATION_DOMAIN};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::ContentId;
use id_core::signed_envelope::Envelope;
use redb::{ReadableDatabase as _, ReadableTable};
use serde::{Deserialize, Serialize};

use super::{
    ChangeKind, ChangelogEntry, Checkpoint, DocumentLog, EntryDraft, EntryRef, GRAPH, MAX_INDEX,
    PROFILE, RECORDS, SignedEntry, descriptor, get, history, key, object_id, put, store_entry,
};
use crate::collab_graph::{Descriptor, graph, level};

const SCHEMA: &str = "id.collab.access/v1";
const MAX_RECORD: usize = 1024 * 1024;
const MAX_EVENTS: usize = 4096;
pub(super) const MAX_HISTORY: usize = 16 * 1024 * 1024;

/// The actor signs a record containing the complete original evidence.
#[derive(Clone, PartialEq, Eq)]
pub enum AccessOp {
    /// Canonical v2 capability envelope.
    Grant(Envelope),
    /// Signed revocation of a previously admitted grant.
    Revoke(Envelope),
    /// Canonical group.event bytes from the verified group log.
    Membership(Vec<u8>),
}

/// Current authorization and the chain position reviewed by the signer.
#[derive(Clone, Copy)]
pub struct AccessChange<'a> {
    /// The actor's own key, independently matched to the grant or group event.
    pub signer: &'a SigningKey,
    /// Time at admission in UTC Unix milliseconds.
    pub at_ms: u64,
    /// Authorized classification ceiling.
    pub ceiling: &'a str,
    /// Last retained document entry, or None at genesis.
    pub expected_head: Option<Checkpoint>,
}

/// One private decision and its verified position in the document history.
#[derive(Clone, PartialEq, Eq)]
pub struct AccessEvent {
    /// Full canonical evidence, including the original grant signature.
    pub op: AccessOp,
    /// Direct actor key verified by the talk-page chain.
    pub actor: [u8; 32],
    /// Admitted time in Unix milliseconds.
    pub at_ms: u64,
    /// Graph content ID of the signed entry, including its predecessor.
    pub authority: String,
    /// Exact signed change.
    pub entry: ChangelogEntry,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: String,
    doc: String,
    classification: String,
    actor: String,
    kind: String,
    payload: String,
}

fn registration(doc: &str) -> String {
    format!("{doc}/access-descriptor")
}

pub(super) fn registered(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    ceiling: &str,
) -> Result<Descriptor> {
    ensure!(graph(doc), "invalid document ID");
    if rows.get(doc)?.is_some() {
        return descriptor(rows, doc, ceiling);
    }
    let d: Descriptor = get(rows, &registration(doc))?.context("unknown document")?;
    ensure!(
        d.owner.kind == "group" && d.id()? == doc && level(&d.classification)? <= level(ceiling)?,
        "access descriptor refused"
    );
    Ok(d)
}

// id-events depends on this crate. Check the signed group.event framing
// here. The host compares the full bytes with an independently verified
// group feed and folds its membership semantics before committing.
fn group_frame(bytes: &[u8], d: &Descriptor, actor: &[u8; 32]) -> Result<()> {
    let value = DecodeOptions::new()
        .strictness(Strictness::STRICT)
        .recursion_limit(16)
        .length_limit(MAX_RECORD as u64)
        .oom_mitigation(64)
        .decode_owned(bytes)?;
    ensure!(value.encode() == bytes, "noncanonical group operation");
    let Value::Array(items) = value else {
        anyhow::bail!("expected group operation")
    };
    let [
        Value::TextString(tag),
        Value::Unsigned(2),
        Value::ByteString(id),
        Value::ByteString(author),
        Value::Array(after),
        group,
        _,
        Value::Array(body),
    ] = items.as_slice()
    else {
        anyhow::bail!("invalid group event header")
    };
    ensure!(
        tag == "group.event"
            && author.as_ref() == actor
            && id.len() == 32
            && after.len() <= 256
            && body.len() == 2,
        "group event actor or framing"
    );
    let named = match group {
        Value::ByteString(hash) => hash,
        value
            if *value == Value::null()
                && matches!(&body[0], Value::TextString(kind) if kind == "create") =>
        {
            id
        }
        _ => anyhow::bail!("missing group ID"),
    };
    ensure!(
        format!("{GRAPH}{}", hex::encode(named.as_ref())) == d.owner.id,
        "group mismatch"
    );
    Ok(())
}

impl Record {
    fn new(d: &Descriptor, op: &AccessOp, actor: [u8; 32]) -> Result<Self> {
        match op {
            AccessOp::Membership(bytes) => ensure!(bytes.len() <= MAX_RECORD, "group event budget"),
            AccessOp::Grant(e) | AccessOp::Revoke(e) => {
                ensure!(e.payload.len() <= 64 * 1024, "grant payload budget")
            }
        }
        let (kind, bytes) = match op {
            AccessOp::Grant(envelope) => ("grant", envelope.canonical_bytes()?),
            AccessOp::Revoke(envelope) => ("revoke", envelope.canonical_bytes()?),
            AccessOp::Membership(bytes) => ("membership", bytes.clone()),
        };
        ensure!(bytes.len() <= MAX_RECORD, "access record budget");
        Ok(Self {
            schema: SCHEMA.into(),
            doc: d.id()?,
            classification: d.classification.clone(),
            actor: hex::encode(actor),
            kind: kind.into(),
            payload: hex::encode(bytes),
        })
    }

    fn operation(&self, d: &Descriptor, actor: [u8; 32]) -> Result<AccessOp> {
        ensure!(
            d.owner.kind == "group"
                && self.schema == SCHEMA
                && self.doc == d.id()?
                && self.classification == d.classification
                && self.actor == hex::encode(actor)
                && self.payload.len() <= 2 * MAX_RECORD,
            "access scope"
        );
        let bytes = hex::decode(&self.payload)?;
        ensure!(
            hex::encode(&bytes) == self.payload,
            "access payload encoding"
        );
        if self.kind == "membership" {
            group_frame(&bytes, d, &actor)?;
            return Ok(AccessOp::Membership(bytes));
        }
        let envelope = Envelope::decode(&bytes)?;
        ensure!(
            envelope.body.key == actor && envelope.payload.len() <= 64 * 1024,
            "wrong access signer or grant size"
        );
        let dispatch = ProfileDispatch::default();
        if self.kind == "grant" {
            let grant = GrantV2::open(&envelope, &dispatch)?;
            ensure!(grant.area.namespace == d.owner.id, "grant namespace");
            return Ok(AccessOp::Grant(envelope));
        }
        ensure!(
            self.kind == "revoke" && envelope.domain() == REVOCATION_DOMAIN,
            "unknown access operation"
        );
        envelope.verify(&dispatch)?;
        Ok(AccessOp::Revoke(envelope))
    }

    fn id(&self) -> Result<ContentId> {
        Ok(ContentId::of_bytes(PROFILE, &serde_json::to_vec(self)?)?)
    }

    fn charge(&self, budget: &mut usize) -> Result<()> {
        *budget = budget
            .checked_sub(self.payload.len() / 2)
            .context("access history budget")?;
        Ok(())
    }
}

fn entry_key(doc: &str, suffix: &str, seq: u64) -> String {
    format!("{doc}/changelog/{seq:016x}/access-{suffix}")
}

fn event(op: AccessOp, entry: ChangelogEntry) -> Result<AccessEvent> {
    Ok(AccessEvent {
        actor: *entry.signed().actor(),
        at_ms: entry.signed().authored_at(),
        authority: format!("{GRAPH}{}", hex::encode(entry.entry_hash()?.digest())),
        entry,
        op,
    })
}

pub(super) fn read(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    classification: &str,
    suffix: &str,
    name: &str,
    entry: &ChangelogEntry,
    budget: &mut usize,
) -> Result<AccessEvent> {
    let signed = entry.signed();
    ensure!(
        key(suffix)
            && name == entry_key(doc, suffix, signed.seq())
            && signed.kind() == ChangeKind::Mark
            && signed.authored_at() <= MAX_INDEX
            && signed.authored_at() == entry.received_at()
            && signed.summary_hash().is_none(),
        "invalid access entry"
    );
    let d = registered(rows, doc, classification)?;
    let k = format!("{doc}/access/{suffix}");
    let data = rows.get(k.as_str())?.context("missing access record")?;
    ensure!(
        data.value().len() <= 2 * MAX_RECORD + 1024,
        "oversize access record"
    );
    let record: Record = get(rows, &k)?.context("missing access record")?;
    record.charge(budget)?;
    let id = record.id()?;
    ensure!(
        hex::encode(id.digest()) == suffix && signed.refs() == [EntryRef::Content(id)],
        "access reference mismatch"
    );
    event(record.operation(&d, *signed.actor())?, entry.clone())
}

pub(super) fn check_order(events: &[AccessEvent], next: &AccessEvent) -> Result<()> {
    ensure!(
        events.len() < MAX_EVENTS
            && match events.last() {
                None => matches!(next.op, AccessOp::Membership(_)),
                Some(last) => last.at_ms <= next.at_ms,
            },
        "invalid access order or count"
    );
    Ok(())
}

impl DocumentLog {
    /// Verify the chain and original signatures. The host must independently
    /// authorize the reader and rebuild the group and delegation projection.
    pub fn access_history(&self, d: &Descriptor, ceiling: &str) -> Result<Vec<AccessEvent>> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let doc = d.id()?;
        ensure!(
            d.owner.kind == "group" && registered(&rows, &doc, ceiling)? == *d,
            "unexpected access descriptor"
        );
        Ok(history(&rows, &doc, &d.classification, None)?.access)
    }

    /// Append under the retained head. The host must authenticate membership,
    /// grants and revocations from the entire proposed history in verify,
    /// including on retries. The callback must not write to this store.
    pub fn record_access(
        &self,
        d: &Descriptor,
        op: AccessOp,
        change: AccessChange<'_>,
        verify: impl FnOnce(&[AccessEvent]) -> Result<()>,
    ) -> Result<AccessEvent> {
        ensure!(
            d.owner.kind == "group"
                && level(&d.classification)? <= level(change.ceiling)?
                && change.at_ms <= MAX_INDEX,
            "access refused"
        );
        let doc = d.id()?;
        let actor = *change.signer.verifying_key().as_bytes();
        let record = Record::new(d, &op, actor)?;
        record.operation(d, actor)?;
        let id = record.id()?;
        let suffix = hex::encode(id.digest());
        let k = format!("{doc}/access/{suffix}");
        let tx = self.db.begin_write()?;
        let mut rows = tx.open_table(RECORDS)?;
        if rows.get(doc.as_str())?.is_none() && rows.get(registration(&doc).as_str())?.is_none() {
            // This access-only registration cannot open a plaintext document.
            put(&mut rows, &registration(&doc), d)?;
        }
        ensure!(
            registered(&rows, &doc, change.ceiling)? == *d,
            "descriptor mismatch"
        );
        let mut past = history(&rows, &doc, &d.classification, None)?;
        if rows.get(k.as_str())?.is_some() {
            let prior = past.access.last().context("missing access commitment")?;
            let seq = usize::try_from(prior.entry.signed().seq())?;
            let before = seq
                .checked_sub(1)
                .and_then(|i| past.entries.get(i))
                .map(ChangelogEntry::checkpoint)
                .transpose()?;
            ensure!(
                prior.actor == actor
                    && prior.op == op
                    && prior.at_ms == change.at_ms
                    && (change.expected_head == before || change.expected_head == past.head),
                "conflicting access retry"
            );
            verify(&past.access)?;
            return Ok(prior.clone());
        }
        ensure!(
            past.head == change.expected_head,
            "stale access changelog head"
        );
        record.charge(&mut past.access_budget)?;
        let draft = match past.entries.last() {
            None => EntryDraft::genesis(object_id(&doc)?, ChangeKind::Mark, change.at_ms),
            Some(previous) => EntryDraft::after(previous, ChangeKind::Mark, change.at_ms)?,
        };
        let draft = draft.with_refs(vec![EntryRef::Content(id)]);
        let entry = SignedEntry::sign(draft, change.signer)?.receive(change.at_ms);
        let candidate = event(op, entry)?;
        check_order(&past.access, &candidate)?;
        past.access.push(candidate.clone());
        verify(&past.access)?;
        put(&mut rows, &k, &record)?;
        let name = entry_key(&doc, &suffix, candidate.entry.signed().seq());
        store_entry(&mut rows, &doc, &name, past.head, &candidate.entry)?;
        drop(rows);
        tx.commit()?;
        Ok(candidate)
    }
}
