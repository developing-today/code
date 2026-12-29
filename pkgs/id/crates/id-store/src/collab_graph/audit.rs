//! Portable evidence for an independently authorized, closed session.
//! Bodies may be unavailable. The signed headers and close must survive.
use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use redb::ReadableDatabase as _;
use serde::{Deserialize, Serialize};

use super::{
    Batch, Descriptor, DocumentLog, GRAPH, Session, SessionRecord, SignedBatch, Snapshot, level,
    snapshot_bytes, snapshot_id,
};
use crate::talk_page::{
    ChangelogEntry, Checkpoint, Rendered, render_summary, verify_chain_to_head,
};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_BATCHES: usize = 16_384;

/// Keep a header even when its body is no longer local.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    /// Exact signed bytes. A missing header prevents even gap attribution.
    pub header: Vec<u8>,
    /// Original MessagePack bytes, never a re-encoding of the steps.
    pub frame: Option<Vec<u8>>,
}

/// Bundle of the existing document objects. None of these fields are trusted.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    /// Document descriptor.
    pub descriptor: Descriptor,
    /// Exact opening revision.
    pub initial: Snapshot,
    /// Canonical opening PM bytes.
    pub bytes: Vec<u8>,
    /// Original signed session summary.
    pub record: SessionRecord,
    /// Position of this session entry within the document changelog.
    pub close: u64,
    /// Canonical signed entries from genesis to the retained head.
    pub chain: Vec<Vec<u8>>,
    /// Host order, including operations with missing bodies.
    pub operations: Vec<Operation>,
}

/// Independent pins obtained from the authorized opening and signed feed.
/// Never derive these from the recording under review.
#[derive(Clone, Copy)]
pub struct Pins<'a> {
    /// Authenticated opening (including the host and editor version).
    pub opening: &'a Session,
    /// Pinned snapshot, verified against the signed revision.
    pub initial: &'a Snapshot,
    /// Retained document changelog head.
    pub head: Checkpoint,
    /// Authenticated reader clearance.
    pub ceiling: &'a str,
}

impl Recording {
    /// Obtain a bounded transfer. The caller enforces current permission
    /// before reading or sharing any of these private records.
    pub fn capture(
        log: &DocumentLog,
        opening: &Session,
        ceiling: &str,
        owner: Option<[u8; 32]>,
    ) -> Result<Self> {
        let doc = &opening.doc;
        let descriptor = log.descriptor(doc, ceiling)?;
        let (initial, bytes) = match owner {
            Some(owner) => {
                log.verified_snapshot(doc, Some(&opening.initial_head), owner, ceiling)?
            }
            None => {
                ensure!(!log.has_note_witness(doc, ceiling)?, "owner pin required");
                log.snapshot(doc, &opening.initial_head, ceiling)?
            }
        };
        let closed = log
            .session_close(opening, ceiling)?
            .context("live session is captured-only")?;
        let entries = log.document_changelog(doc, ceiling)?;
        let close = closed.entry.signed().seq();
        ensure!(
            entries.get(usize::try_from(close)?) == Some(&closed.entry),
            "missing session commitment"
        );
        let chain = entries
            .iter()
            .map(ChangelogEntry::canonical_bytes)
            .collect::<Result<Vec<_>, _>>()?;
        let mut operations = Vec::new();
        let mut budget = MAX_BYTES;
        if let Some(span) = closed.record.op_log {
            ensure!(span.count <= MAX_BATCHES as u64, "session too large");
            let tx = log.db.begin_read()?;
            let rows = tx.open_table(super::RECORDS)?;
            for i in 0..span.count {
                let (batch, signed) =
                    super::author::read(&rows, opening, &descriptor.classification, i)
                        .with_context(|| format!("batch {i}: invalid recorded operation"))?;
                ensure!(
                    owner.is_none_or(|k| hex::encode(k) == batch.author),
                    "foreign note author"
                );
                budget = budget
                    .checked_sub(signed.header.len() + signed.frame.len())
                    .context("session exceeds recording limit")?;
                operations.push(Operation {
                    header: signed.header,
                    frame: Some(signed.frame),
                });
            }
        }
        ensure!(
            owner.is_some() || !log.has_note_witness(doc, ceiling)?,
            "owner pin required"
        );
        let recording = Self {
            descriptor,
            initial,
            bytes,
            record: closed.record,
            close,
            chain,
            operations,
        };
        recording.bounds()?;
        Ok(recording)
    }

    fn bounds(&self) -> Result<()> {
        ensure!(
            self.chain.len() <= MAX_BATCHES && self.operations.len() <= MAX_BATCHES,
            "recording count limit"
        );
        let mut budget = MAX_BYTES
            .checked_sub(self.bytes.len())
            .context("opening size")?;
        for entry in &self.chain {
            budget = budget.checked_sub(entry.len()).context("changelog size")?;
        }
        for item in &self.operations {
            budget = budget
                .checked_sub(item.header.len())
                .and_then(|n| n.checked_sub(item.frame.as_ref().map_or(0, Vec::len)))
                .context("operation size")?;
        }
        Ok(())
    }

    /// Canonical bounded transport for private storage or transmission.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.bounds()?;
        let bytes = postcard::to_allocvec(self)?;
        ensure!(bytes.len() <= MAX_BYTES, "recording exceeds byte limit");
        Ok(bytes)
    }

    /// Decode structure only. Caller must verify before use.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= MAX_BYTES, "recording exceeds byte limit");
        let (recording, tail) = postcard::take_from_bytes::<Self>(bytes)?;
        ensure!(
            tail.is_empty() && recording.encode()? == bytes,
            "noncanonical recording"
        );
        Ok(recording)
    }

    /// Verify the original session commitment, chain, retained head, signed
    /// headers, author order and every available body. Only accept external
    /// author predecessors verified independently (e.g. another session).
    /// The host must still check historical rights and fold all steps.
    pub fn verify(
        &self,
        pins: Pins<'_>,
        predecessor: impl Fn(&Batch) -> bool,
    ) -> Result<Vec<Batch>> {
        self.bounds()?;
        pins.opening.check()?;
        let doc = &pins.opening.doc;
        let class = &self.descriptor.classification;
        ensure!(
            level(class)? <= level(pins.ceiling)?
                && self.descriptor.id()? == *doc
                && self.record.opening() == *pins.opening
                && self.initial == *pins.initial
                && self.initial.doc == *doc
                && self.initial.head == pins.opening.initial_head
                && self.initial.classification == *class,
            "session or descriptor mismatch"
        );
        let pm = serde_json::from_slice(&self.bytes)?;
        ensure!(
            snapshot_bytes(&pm)? == self.bytes
                && snapshot_id(&pm)? == self.initial.snapshot
                && u64::try_from(self.bytes.len())? == self.initial.bytes,
            "opening snapshot mismatch"
        );
        let object = hex::decode(doc.strip_prefix(GRAPH).context("descriptor ID")?)?;
        let chain = self
            .chain
            .iter()
            .map(|entry| ChangelogEntry::from_canonical_bytes(entry))
            .collect::<Result<Vec<_>, _>>()?;
        verify_chain_to_head(&object, None, &chain, Some(pins.head))?;
        for entry in &chain {
            if entry.signed().summary_hash().is_some() && entry.signed().summary().is_none() {
                ensure!(
                    matches!(render_summary(entry, &chain)?, Some(Rendered::Removed(_))),
                    "unexplained missing summary"
                );
            }
        }
        let entry = chain
            .get(usize::try_from(self.close)?)
            .context("missing close")?;
        self.record.verify(doc, class, entry)?;
        let count = self.record.op_log.map_or(0, |span| span.count);
        ensure!(
            count == u64::try_from(self.operations.len())?,
            "missing signed headers"
        );
        let mut authors: BTreeMap<String, (u64, String)> = BTreeMap::new();
        let mut previous = None;
        let mut version = pins.opening.initial_version;
        let mut batches = Vec::with_capacity(self.operations.len());
        for (index, item) in self.operations.iter().enumerate() {
            let checked = || -> Result<Batch> {
                let (opening, batch) = SignedBatch::verify_header(&item.header)?;
                ensure!(
                    opening == *pins.opening
                        && batch.classification == *class
                        && batch.sequence == u64::try_from(index)?
                        && batch.previous_batch == previous
                        && batch.base_version == version,
                    "wrong session position"
                );
                ensure!(
                    self.record
                        .participants
                        .binary_search(&batch.author)
                        .is_ok(),
                    "unlisted author"
                );
                if let Some((seq, id)) = authors.get(&batch.author) {
                    ensure!(batch.author_sequence > *seq, "repeated author position");
                    if batch.author_sequence == seq + 1 {
                        ensure!(batch.backlink.as_ref() == Some(id), "wrong author backlink");
                    } else {
                        ensure!(predecessor(&batch), "unverified external backlink");
                    }
                } else if batch.author_sequence != 0 {
                    ensure!(predecessor(&batch), "unverified author start");
                }
                if let Some(span) = self.record.op_log {
                    ensure!(
                        (index != 0 || batch.operation == hex::encode(span.first))
                            && (index + 1 != self.operations.len()
                                || batch.operation == hex::encode(span.last)),
                        "operation outside signed close"
                    );
                }
                if let Some(frame) = &item.frame {
                    let signed = SignedBatch {
                        header: item.header.clone(),
                        frame: frame.clone(),
                    };
                    ensure!(signed.decode()?.0 == batch, "body metadata mismatch");
                }
                Ok(batch)
            };
            let batch =
                checked().with_context(|| format!("batch {index}: invalid signed history"))?;
            version = batch.base_version + batch.steps;
            previous = Some(batch.operation.clone());
            authors.insert(
                batch.author.clone(),
                (batch.author_sequence, batch.operation.clone()),
            );
            batches.push(batch);
        }
        Ok(batches)
    }
}
