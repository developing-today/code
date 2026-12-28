//! Signed author logs with a separate host order per session.
use anyhow::{Context as _, Result, ensure};
use p2panda_core::{AnyHeader, Hash, Header, SigningKey};
use redb::{ReadableDatabase as _, ReadableTable};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    DocumentLog, MAX_INDEX, RECORDS, Through, descriptor, get, graph, key, put, revision, wire,
};

const SCHEMA: &str = "id.collab.steps/v1";

/// A conflicting signed header was recorded, without accepting its body.
/// Only an independent writer racing for the same session position may
/// rebase on the accepted stream. The host still checks its subscription.
#[derive(Debug)]
pub struct DocumentConflict {
    /// The committed position the writer must observe before resubmitting.
    /// Author forks and unrelated histories never receive a rebase hint.
    pub rebase_at: Option<u64>,
}

impl std::fmt::Display for DocumentConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("conflicting signed document operation")
    }
}

impl std::error::Error for DocumentConflict {}

/// Authenticated session opening. A reset requires another session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Session {
    /// Graph document ID.
    pub doc: String,
    /// Session identifier.
    pub session: String,
    /// Hosting node's key.
    pub host: String,
    /// Signed checkpoint revision.
    pub initial_head: String,
    /// PM version at the opening checkpoint.
    pub initial_version: u64,
}

impl Session {
    pub(super) fn check(&self) -> Result<()> {
        ensure!(
            graph(&self.doc)
                && key(&self.host)
                && key(&self.initial_head)
                && self.initial_version <= MAX_INDEX
                && (1..=512).contains(&self.session.len()),
            "invalid session"
        );
        Ok(())
    }
}

/// Decoded interchange projection. Author and operation identity come
/// exclusively from the verified header, never the editor's clientID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Batch {
    /// Record schema.
    pub schema: String,
    /// Document ID.
    pub doc: String,
    /// Signed classification.
    pub classification: String,
    /// Host session.
    pub session: String,
    /// Host node.
    pub host: String,
    /// Zero-based position across all authors.
    pub sequence: u64,
    /// Previous session operation, if any.
    pub previous_batch: Option<String>,
    /// Ed25519 signer.
    pub author: String,
    /// Per-document p2panda author position.
    pub author_sequence: u64,
    /// Author's previous operation, if any.
    pub backlink: Option<String>,
    /// Hash of the complete signed header.
    pub operation: String,
    /// Point-in-time authorization evidence.
    pub authority: String,
    /// Version immediately before this batch.
    pub base_version: u64,
    /// Number of accepted steps.
    pub steps: u64,
    /// Encoded step bytes without framing.
    pub step_bytes: u64,
    /// Original MessagePack frame length.
    pub frame_bytes: u64,
    /// Raw body digest.
    pub body_hash: String,
    /// Payload encoding.
    pub encoding: String,
}

impl Batch {
    /// Capture the exact replay frontier for a checkpoint.
    pub fn through(&self) -> Through {
        Through {
            session: self.session.clone(),
            sequence: self.sequence,
            operation: self.operation.clone(),
            version: self.base_version + self.steps,
        }
    }
}

// The first operation must also commit to the session's starting state.
// These two opening pins are checked against the authenticated Session;
// they are not additional fields in the public batch projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Extension {
    schema: String,
    doc: String,
    classification: String,
    session: String,
    host: String,
    initial_head: String,
    initial_version: u64,
    sequence: u64,
    previous_batch: Option<String>,
    authority: String,
    base_version: u64,
    steps: u64,
    step_bytes: u64,
    encoding: String,
}

/// The two original byte strings of one p2panda operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedBatch {
    /// Signed p2panda header.
    #[serde(with = "serde_bytes")]
    pub header: Vec<u8>,
    /// Unmodified client frame.
    #[serde(with = "serde_bytes")]
    pub frame: Vec<u8>,
}

impl SignedBatch {
    /// Verify the signature and body, returning metadata, steps and the
    /// rebasing token. This does not confer permission to edit.
    pub fn decode(&self) -> Result<(Batch, Vec<Value>, u64)> {
        let (_, batch, frame) = self.checked()?;
        Ok((batch, frame.steps, frame.client))
    }

    pub(super) fn checked(&self) -> Result<(Session, Batch, wire::Frame)> {
        let (session, batch) = Self::verify_header(&self.header)?;
        ensure!(
            u64::try_from(self.frame.len())? == batch.frame_bytes
                && Hash::digest(&self.frame).to_hex() == batch.body_hash,
            "batch commitment mismatch"
        );
        let frame = wire::decode(&self.frame)?;
        ensure!(
            frame.base == batch.base_version
                && frame.bytes == batch.step_bytes
                && u64::try_from(frame.steps.len())? == batch.steps,
            "invalid signed batch"
        );
        Ok((session, batch, frame))
    }

    /// Verify the signed position and body commitment without asserting
    /// availability or validity of the actual frame. Use decode for that.
    pub fn verify_header(bytes: &[u8]) -> Result<(Session, Batch)> {
        ensure!(
            bytes.len() <= id_core::frames::MAX_FRAME_BYTES,
            "oversize header"
        );
        // Follow chain::decode: AnyHeader performs strict signature checking
        // in release builds. Never rely on the typed Header::verify helper.
        crate::chain::canonical_value(bytes)?;
        let header = Header::<Extension>::try_from(AnyHeader::decode(bytes)?)?;
        let hash = header.payload_hash.context("missing frame commitment")?;
        let frame_bytes = u64::from(header.payload_size);
        ensure!(
            header.encode() == bytes && frame_bytes <= id_core::frames::MAX_FRAME_BYTES as u64,
            "invalid header encoding or length"
        );
        let x = header.extensions;
        let session = Session {
            doc: x.doc.clone(),
            session: x.session.clone(),
            host: x.host.clone(),
            initial_head: x.initial_head,
            initial_version: x.initial_version,
        };
        session.check()?;
        super::level(&x.classification)?;
        ensure!(
            x.schema == SCHEMA
                && x.encoding == "msgpack"
                && graph(&x.authority)
                && x.sequence <= MAX_INDEX
                && (x.sequence == 0) == x.previous_batch.is_none()
                && x.previous_batch.as_deref().is_none_or(key)
                && (x.sequence != 0 || x.base_version == session.initial_version)
                && (header.seq_num == 0) == header.backlink.is_none()
                && (1..=1000).contains(&x.steps)
                && x.base_version <= MAX_INDEX - x.steps
                && (x.steps..=wire::STEP_BYTES as u64).contains(&x.step_bytes)
                && x.step_bytes < frame_bytes,
            "invalid signed batch"
        );
        let batch = Batch {
            schema: x.schema,
            doc: x.doc,
            classification: x.classification,
            session: x.session,
            host: x.host,
            sequence: x.sequence,
            previous_batch: x.previous_batch,
            author: hex::encode(header.verifying_key.as_bytes()),
            author_sequence: u64::from(header.seq_num),
            backlink: header.backlink.map(|h| hex::encode(h.as_bytes())),
            operation: hex::encode(Hash::digest(bytes).as_bytes()),
            authority: x.authority,
            base_version: x.base_version,
            steps: x.steps,
            step_bytes: x.step_bytes,
            frame_bytes,
            body_hash: hex::encode(hash.as_bytes()),
            encoding: x.encoding,
        };
        Ok((session, batch))
    }
}

pub(super) fn slot(doc: &str, session: &str) -> String {
    format!(
        "{doc}/session/{}",
        Hash::digest(session.as_bytes()).to_hex()
    )
}

#[derive(Default, Serialize, Deserialize)]
struct Tip {
    next: u64,
    previous: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Cursor {
    opening: Session,
    sequence: u64,
    previous: Option<String>,
    version: u64,
}

impl Cursor {
    fn new(opening: &Session) -> Self {
        Self {
            opening: opening.clone(),
            sequence: 0,
            previous: None,
            version: opening.initial_version,
        }
    }

    fn advance(&mut self, batch: &Batch) -> Result<()> {
        ensure!(
            batch.sequence == self.sequence
                && batch.previous_batch == self.previous
                && batch.base_version == self.version,
            "discontinuous session"
        );
        self.previous = Some(batch.operation.clone());
        self.sequence += 1;
        self.version = batch.base_version + batch.steps;
        Ok(())
    }
}

fn current(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    session: &Session,
    ceiling: &str,
) -> Result<(Cursor, String)> {
    session.check()?;
    let d = descriptor(rows, &session.doc, ceiling)?;
    revision(rows, &session.doc, &session.initial_head, &d)?;
    let k = slot(&session.doc, &session.session);
    let cursor: Cursor = get(rows, &k)?.unwrap_or_else(|| Cursor::new(session));
    ensure!(
        cursor.opening == *session && cursor.sequence <= MAX_INDEX && cursor.version <= MAX_INDEX,
        "session opening mismatch"
    );
    if cursor.sequence != 0 {
        let (batch, _) = read(rows, session, &d.classification, cursor.sequence - 1)?;
        ensure!(
            Some(batch.operation) == cursor.previous
                && batch.base_version + batch.steps == cursor.version,
            "broken session frontier"
        );
    } else {
        ensure!(
            cursor.previous.is_none()
                && cursor.version == session.initial_version
                && rows.get(format!("{k}/0").as_str())?.is_none(),
            "missing session frontier"
        );
    }
    Ok((cursor, d.classification))
}

pub(super) fn read(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    session: &Session,
    classification: &str,
    sequence: u64,
) -> Result<(Batch, SignedBatch)> {
    let position = format!("{}/{sequence}", slot(&session.doc, &session.session));
    let row = rows.get(position.as_str())?.context("missing batch")?;
    // Two bounded byte strings and their postcard lengths, before allocation.
    ensure!(
        row.value().len() <= 2 * id_core::frames::MAX_FRAME_BYTES + 20,
        "oversize batch"
    );
    let (signed, tail) = postcard::take_from_bytes::<SignedBatch>(row.value())?;
    ensure!(tail.is_empty(), "trailing operation data");
    let (opening, b, _) = signed.checked()?;
    ensure!(
        opening == *session && b.classification == classification && b.sequence == sequence,
        "batch out of position"
    );
    let author = format!("{}/author/{}", b.doc, b.author);
    let tip: Tip = get(rows, &author)?.context("missing author log")?;
    ensure!(
        tip.next > b.author_sequence
            && get::<String>(rows, &format!("{author}/{}", b.author_sequence))?.as_ref()
                == Some(&b.operation)
            && (tip.next != b.author_sequence + 1 || tip.previous.as_ref() == Some(&b.operation)),
        "author position mismatch"
    );
    if b.author_sequence > 0 {
        ensure!(
            get::<String>(rows, &format!("{author}/{}", b.author_sequence - 1))? == b.backlink,
            "author backlink mismatch"
        );
    }
    Ok((b, signed))
}

// Walk the signed predecessors at the same database cut as the close.
// A batch may contain many steps. Count operations, not PM positions.
pub(super) fn verified_span(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    session: &Session,
    ceiling: &str,
    participants: &[String],
) -> Result<(Option<crate::talk_page::OpLogRange>, Option<Through>)> {
    let (cursor, classification) = current(rows, session, ceiling)?;
    let Some(last) = cursor.previous else {
        return Ok((None, None));
    };
    let mut expected = Some(last.clone());
    let mut version = cursor.version;
    let mut seen = std::collections::BTreeSet::new();
    let mut first = [0; 32];
    for sequence in (0..cursor.sequence).rev() {
        let (op, _) = read(rows, session, &classification, sequence)?;
        ensure!(
            participants.binary_search(&op.author).is_ok(),
            "author absent from roster"
        );
        ensure!(
            expected.as_ref() == Some(&op.operation) && op.base_version + op.steps == version,
            "broken session predecessor"
        );
        first = hex::decode(&op.operation)?.as_slice().try_into()?;
        ensure!(seen.insert(first), "duplicate session operation");
        expected = op.previous_batch;
        version = op.base_version;
    }
    ensure!(
        expected.is_none() && version == session.initial_version,
        "broken session origin"
    );
    Ok((
        Some(crate::talk_page::OpLogRange {
            first,
            last: hex::decode(&last)?.as_slice().try_into()?,
            count: cursor.sequence,
        }),
        Some(Through {
            session: session.session.clone(),
            sequence: cursor.sequence - 1,
            operation: last,
            version: cursor.version,
        }),
    ))
}

pub(super) fn verify_through(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    through: &Through,
    classification: &str,
) -> Result<Session> {
    let cursor: Cursor = get(rows, &slot(doc, &through.session))?.context("unknown session")?;
    ensure!(
        cursor.opening.doc == doc
            && cursor.opening.session == through.session
            && through.sequence < cursor.sequence,
        "invalid frontier"
    );
    let (batch, _) = read(rows, &cursor.opening, classification, through.sequence)?;
    ensure!(batch.through() == *through, "checkpoint batch mismatch");
    Ok(cursor.opening)
}

impl DocumentLog {
    /// Author-side operation construction. The key belongs to the editor,
    /// never to the host acting as the editor. Signing commits no log state.
    pub fn sign(
        &self,
        session: &Session,
        key: &SigningKey,
        authority: &str,
        frame: &[u8],
    ) -> Result<SignedBatch> {
        let decoded = wire::decode(frame)?;
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let (cursor, classification) = current(&rows, session, "sensitive")?;
        ensure!(
            rows.get(super::close::record_key(session).as_str())?
                .is_none(),
            "closed session"
        );
        ensure!(
            graph(authority) && decoded.base == cursor.version,
            "stale or unauthorized frame"
        );
        let author = hex::encode(key.verifying_key().as_bytes());
        let log = format!("{}/author/{author}", session.doc);
        let tip: Tip = get(&rows, &log)?.unwrap_or_default();
        let backlink = match &tip.previous {
            Some(prev) => Some(Hash::from_bytes(hex::decode(prev)?.as_slice().try_into()?)),
            None => None,
        };
        ensure!((tip.next == 0) == backlink.is_none(), "broken author log");
        let ext = Extension {
            schema: SCHEMA.into(),
            doc: session.doc.clone(),
            classification,
            session: session.session.clone(),
            host: session.host.clone(),
            initial_head: session.initial_head.clone(),
            initial_version: session.initial_version,
            sequence: cursor.sequence,
            previous_batch: cursor.previous,
            authority: authority.into(),
            base_version: decoded.base,
            steps: u64::try_from(decoded.steps.len())?,
            step_bytes: decoded.bytes,
            encoding: "msgpack".into(),
        };
        let header = Header::<Extension>::builder()
            .seq_num(u32::try_from(tip.next)?)
            .backlink(backlink)
            .body(frame)
            .build(key, ext)
            .encode();
        Ok(SignedBatch {
            header,
            frame: frame.to_vec(),
        })
    }

    /// Under the editor version lock, authenticate the authority evidence
    /// and stage the *entire* batch with check_steps_in_doc. A duplicate is
    /// authorized again but is never applied twice. Publish only after commit.
    pub fn accept(
        &self,
        session: &Session,
        signed: &SignedBatch,
        authorize: impl FnOnce(&Batch) -> bool,
        validate: impl FnOnce(&[Value]) -> Result<()>,
    ) -> Result<Batch> {
        let (opening, batch, frame) = signed.checked()?;
        ensure!(opening == *session, "foreign session");
        let tx = self.db.begin_write()?;
        let mut rows = tx.open_table(RECORDS)?;
        let (mut cursor, classification) = current(&rows, session, "sensitive")?;
        ensure!(
            batch.classification == classification && authorize(&batch),
            "not authorized"
        );
        // Idempotent delivery of an already accepted operation remains
        // valid. A sealed session never accepts another operation.
        if rows
            .get(super::close::record_key(session).as_str())?
            .is_some()
        {
            let (old, stored) =
                read(&rows, session, &classification, batch.sequence).context("closed session")?;
            ensure!(
                stored == *signed && batch.sequence < cursor.sequence,
                "closed session"
            );
            return Ok(old);
        }
        let slot = slot(&batch.doc, &batch.session);
        let author = format!("{}/author/{}", batch.doc, batch.author);
        let tip: Tip = get(&rows, &author)?.unwrap_or_default();
        let mut rebase_at = None;
        if batch.sequence < cursor.sequence {
            let (old, stored) = read(&rows, session, &classification, batch.sequence)?;
            if stored == *signed {
                return Ok(old);
            }
            if old.author != batch.author
                && old.previous_batch == batch.previous_batch
                && old.base_version == batch.base_version
                && batch.author_sequence == tip.next
                && batch.backlink == tip.previous
                && (tip.next == 0
                    || get::<String>(&rows, &format!("{author}/{}", tip.next - 1))? == tip.previous)
            {
                rebase_at = Some(batch.sequence);
            }
        }
        if batch.sequence < cursor.sequence || batch.author_sequence < tip.next {
            // Keep the conflicting signed commitment, never an accepted
            // operation or a second copy of the unapproved editor body.
            let conflict = format!("{}/conflict/{}", batch.doc, batch.operation);
            rows.insert(conflict.as_str(), signed.header.as_slice())?;
            drop(rows);
            tx.commit()?;
            return Err(DocumentConflict { rebase_at }.into());
        }
        ensure!(
            batch.author_sequence == tip.next && batch.backlink == tip.previous,
            "author position mismatch"
        );
        let entry = format!("{author}/{}", batch.author_sequence);
        let position = format!("{slot}/{}", batch.sequence);
        ensure!(
            rows.get(entry.as_str())?.is_none() && rows.get(position.as_str())?.is_none(),
            "occupied document position"
        );
        if tip.next > 0 {
            ensure!(
                get::<String>(&rows, &format!("{author}/{}", tip.next - 1))? == tip.previous,
                "broken author tip"
            );
        }
        cursor.advance(&batch)?;
        validate(&frame.steps)?;
        rows.insert(position.as_str(), postcard::to_allocvec(signed)?.as_slice())?;
        put(&mut rows, &slot, &cursor)?;
        put(&mut rows, &entry, &batch.operation)?;
        put(
            &mut rows,
            &author,
            &Tip {
                next: tip.next + 1,
                previous: Some(batch.operation.clone()),
            },
        )?;
        drop(rows);
        tx.commit()?;
        Ok(batch)
    }

    /// Read a bounded suffix after an exact, inclusive cursor. The host pins
    /// the current durable tip under its version lock. A stale host must
    /// reopen rather than subscribe at a watermark it did not commit.
    ///
    /// At most 32 batches and 4 MiB of signed bytes. Zero limit verifies
    /// only the bounds. Recheck historical authority on the cursor itself
    /// and each returned operation. The caller separately gates viewer access.
    pub fn batch_range(
        &self,
        session: &Session,
        ceiling: &str,
        after: Option<&Through>,
        tip: Option<&Through>,
        limit: usize,
        mut authorized: impl FnMut(&Batch) -> bool,
    ) -> Result<Vec<(Batch, SignedBatch)>> {
        ensure!(limit <= 32, "document page too large");
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let (end, classification) = current(&rows, session, ceiling)?;
        let pinned = match tip {
            Some(t) => {
                t.session == session.session
                    && t.sequence.checked_add(1) == Some(end.sequence)
                    && Some(&t.operation) == end.previous.as_ref()
                    && t.version == end.version
            }
            None => end.sequence == 0,
        };
        ensure!(pinned, "session tip changed");
        let mut cursor = Cursor::new(session);
        if let Some(anchor) = after {
            ensure!(
                anchor.session == session.session && anchor.sequence < end.sequence,
                "invalid document cursor"
            );
            let (batch, _) = read(&rows, session, &classification, anchor.sequence)?;
            ensure!(
                batch.through() == *anchor && authorized(&batch),
                "unverified document cursor"
            );
            cursor.sequence = anchor.sequence + 1;
            cursor.previous = Some(batch.operation);
            cursor.version = anchor.version;
        }
        let mut result = Vec::new();
        let mut available = 4 * 1024 * 1024;
        while cursor.sequence < end.sequence && result.len() < limit {
            let (batch, signed) = read(&rows, session, &classification, cursor.sequence)?;
            let cost = signed.header.len() + signed.frame.len();
            if cost > available {
                ensure!(!result.is_empty(), "oversize document batch");
                break;
            }
            cursor.advance(&batch)?;
            ensure!(authorized(&batch), "historical authority missing");
            available -= cost;
            result.push((batch, signed));
        }
        if cursor.sequence == end.sequence {
            ensure!(
                cursor.previous == end.previous && cursor.version == end.version,
                "broken session tip"
            );
        }
        Ok(result)
    }

    /// Read a complete host stream in accepted order, checking signatures,
    /// payload commitments, positions and both independent chains.
    pub fn batches(&self, session: &Session, ceiling: &str) -> Result<Vec<(Batch, SignedBatch)>> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let (end, classification) = current(&rows, session, ceiling)?;
        let mut cursor = Cursor::new(session);
        let mut result = Vec::new();
        for i in 0..end.sequence {
            let pair = read(&rows, session, &classification, i)
                .with_context(|| format!("invalid batch at sequence {i}"))?;
            cursor.advance(&pair.0)?;
            result.push(pair);
        }
        ensure!(
            cursor.previous == end.previous && cursor.version == end.version,
            "broken session tip"
        );
        Ok(result)
    }
}
