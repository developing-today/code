//! Session closure under the same redb write lock as acceptance (#32508).
//! Only the admitted host signs. The enclosing authority authenticates every
//! member, including silent readers and participants who already disconnected.

use anyhow::{Context as _, Result, ensure};
use ed25519_dalek::{SigningKey, VerifyingKey};
use id_core::id_shape::{ContentId, HashProfile};
use redb::{ReadableDatabase as _, ReadableTable};
use serde::{Deserialize, Serialize};

use super::{
    DocumentLog, GRAPH, MAX_INDEX, RECORDS, Session, Through, author, descriptor, get, key, put,
};
use crate::talk_page::{
    ChangeKind, ChangelogEntry, Checkpoint, EntryDraft, EntryRef, OpLogRange, SignedEntry,
    verify_chain_to_head,
};

pub(super) mod access;
pub(super) mod merge;

const SCHEMA: &str = "id.collab.session/v1";
const PROFILE: HashProfile = HashProfile::RawBlake3_256;

/// Evidence supplied by the session authority at the serialization boundary.
#[derive(Clone, Copy)]
pub struct SessionClose<'a> {
    /// Full admitted roster, independent of which participants wrote edits.
    pub participants: &'a [[u8; 32]],
    /// Admitted opening time in Unix milliseconds.
    pub opened_at: u64,
    /// End time in Unix milliseconds. The first committed value wins.
    pub closed_at: u64,
    /// Independently checked reader and writer clearance.
    pub ceiling: &'a str,
    /// Last accepted batch at the host, or None for an empty session.
    pub expected_through: Option<&'a Through>,
    /// Last verified document entry, or None at genesis.
    pub expected_head: Option<Checkpoint>,
}

/// Compact serialization order is part of the #32506 content commitment.
/// The participant list is sensitive. Only expose it to cleared readers.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionRecord {
    /// Interchange schema.
    pub schema: String,
    /// Graph descriptor ID.
    pub doc: String,
    /// Descriptor classification.
    pub classification: String,
    /// Session identifier.
    pub session: String,
    /// Pinned hosting node.
    pub host: String,
    /// Authenticated keys, sorted by byte value.
    pub participants: Vec<String>,
    /// Opening time in Unix milliseconds.
    pub opened_at: u64,
    /// Closing time in Unix milliseconds.
    pub closed_at: u64,
    /// Initial revision.
    pub initial_head: String,
    /// PM version at the opening checkpoint.
    pub initial_version: u64,
    /// Exactly the signed batch span. Empty sessions have no span.
    #[serde(with = "range")]
    pub op_log: Option<OpLogRange>,
}

/// A durable summary and its host-signed changelog commitment.
#[derive(Clone, PartialEq, Eq)]
pub struct ClosedSession {
    /// Classification-scoped summary.
    pub record: SessionRecord,
    /// Direct host signature, with no participant or cursor details inline.
    pub entry: ChangelogEntry,
}

mod range {
    use super::*;
    use serde::{Deserializer, Serializer, de::Error as _};

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Wire {
        first: String,
        last: String,
        count: u64,
    }

    pub(super) fn serialize<S: Serializer>(
        span: &Option<OpLogRange>,
        out: S,
    ) -> Result<S::Ok, S::Error> {
        span.map(|r| Wire {
            first: hex::encode(r.first),
            last: hex::encode(r.last),
            count: r.count,
        })
        .serialize(out)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        input: D,
    ) -> Result<Option<OpLogRange>, D::Error> {
        let raw = |s: &str| -> Result<[u8; 32], D::Error> {
            let mut bytes = [0; 32];
            hex::decode_to_slice(s, &mut bytes).map_err(D::Error::custom)?;
            Ok(bytes)
        };
        Option::<Wire>::deserialize(input)?
            .map(|r| {
                Ok(OpLogRange {
                    first: raw(&r.first)?,
                    last: raw(&r.last)?,
                    count: r.count,
                })
            })
            .transpose()
    }
}

pub(super) fn record_key(session: &Session) -> String {
    format!("{}/close", author::slot(&session.doc, &session.session))
}

fn object_id(doc: &str) -> Result<Vec<u8>> {
    Ok(hex::decode(
        doc.strip_prefix(GRAPH).context("descriptor digest")?,
    )?)
}

fn roster(keys: &[[u8; 32]]) -> Result<Vec<String>> {
    let mut sorted = Vec::with_capacity(keys.len());
    for key in keys {
        ensure!(
            !VerifyingKey::from_bytes(key)?.is_weak(),
            "invalid participant"
        );
        sorted.push(hex::encode(key));
    }
    sorted.sort_unstable();
    ensure!(
        sorted.windows(2).all(|w| w[0] != w[1]),
        "duplicate participant"
    );
    Ok(sorted)
}

impl SessionRecord {
    fn refs(&self) -> Result<Vec<EntryRef>> {
        let mut refs = vec![EntryRef::Content(ContentId::of_bytes(
            PROFILE,
            &serde_json::to_vec(self)?,
        )?)];
        if let Some(range) = self.op_log {
            refs.push(EntryRef::OpLog(range));
        }
        Ok(refs)
    }

    pub(super) fn opening(&self) -> Session {
        Session {
            doc: self.doc.clone(),
            session: self.session.clone(),
            host: self.host.clone(),
            initial_head: self.initial_head.clone(),
            initial_version: self.initial_version,
        }
    }

    pub(super) fn verify(
        &self,
        doc: &str,
        classification: &str,
        entry: &ChangelogEntry,
    ) -> Result<()> {
        let signed = entry.signed();
        ensure!(
            self.schema == SCHEMA
                && self.doc == doc
                && self.classification == classification
                && self.opened_at <= self.closed_at
                && self.closed_at <= MAX_INDEX
                && self.initial_version <= MAX_INDEX
                && key(&self.initial_head)
                && (1..=512).contains(&self.session.len()),
            "invalid session record"
        );
        ensure!(
            self.participants.windows(2).all(|w| w[0] < w[1]),
            "invalid participant order"
        );
        for member in &self.participants {
            ensure!(
                key(member)
                    && !VerifyingKey::from_bytes(hex::decode(member)?.as_slice().try_into()?)?
                        .is_weak(),
                "invalid participant"
            );
        }
        // Exact refs rule out proxy signatures and extra inline data.
        ensure!(
            signed.kind() == ChangeKind::Session
                && signed.refs() == self.refs()?
                && signed.summary_hash().is_none()
                && self.host == hex::encode(signed.actor())
                && signed.authored_at() == self.closed_at
                && entry.received_at() == self.closed_at,
            "session commitment mismatch"
        );
        Ok(())
    }
}

// The table's lexical order is the document order. The suffix is a private
// lookup key, never a peer-controlled URL or a second changelog commitment.
fn entry_key(session: &Session, seq: u64) -> String {
    format!(
        "{}/changelog/{seq:016x}/{}",
        session.doc,
        p2panda_core::Hash::digest(session.session.as_bytes()).to_hex()
    )
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    seq: u64,
    digest: [u8; 32],
}

struct History {
    access: Vec<access::AccessEvent>,
    access_budget: usize,
    entries: Vec<ChangelogEntry>,
    selected: Option<ClosedSession>,
    head: Option<Checkpoint>,
}

fn history(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    classification: &str,
    session: Option<&Session>,
) -> Result<History> {
    let mut access = Vec::new();
    let mut access_budget = access::MAX_HISTORY;
    let mut entries = Vec::new();
    let mut selected = None;
    let prefix = format!("{doc}/changelog/");
    let mut seen = std::collections::BTreeSet::new();
    for item in rows.range(prefix.as_str()..)? {
        let (name, bytes) = item?;
        let Some(rest) = name.value().strip_prefix(&prefix) else {
            break;
        };
        let (_, suffix) = rest.split_once('/').context("invalid session index")?;
        ensure!(seen.insert(suffix.to_owned()), "repeated document entry");
        let entry = ChangelogEntry::from_canonical_bytes(bytes.value())?;
        if let Some(hash) = suffix.strip_prefix("access-") {
            let event = access::read(
                rows,
                doc,
                classification,
                hash,
                name.value(),
                &entry,
                &mut access_budget,
            )?;
            access::check_order(&access, &event)?;
            access.push(event);
            entries.push(entry);
            continue;
        }
        if let Some(head) = suffix.strip_prefix("merge-") {
            merge::check(rows, doc, classification, head, name.value(), &entry)?;
            entries.push(entry);
            continue;
        }
        ensure!(key(suffix), "invalid session index");
        let record: SessionRecord = get(rows, &format!("{doc}/session/{suffix}/close"))?
            .context("missing session record")?;
        let opening = record.opening();
        ensure!(
            name.value() == entry_key(&opening, entry.signed().seq()),
            "wrong session index"
        );
        record.verify(doc, classification, &entry)?;
        if let Some(wanted) = session.filter(|s| s.session == opening.session) {
            ensure!(wanted == &opening, "different session opening");
            selected = Some(ClosedSession {
                record,
                entry: entry.clone(),
            });
        }
        entries.push(entry);
    }
    let retained = get::<Head>(rows, &format!("{doc}/changelog-head"))?.map(|h| Checkpoint {
        seq: h.seq,
        hash: ContentId::new(PROFILE, h.digest),
    });
    let head = verify_chain_to_head(&object_id(doc)?, None, &entries, retained)?;
    if let Some(wanted) = session {
        ensure!(
            rows.get(record_key(wanted).as_str())?.is_some() == selected.is_some(),
            "missing session commitment"
        );
    }
    Ok(History {
        entries,
        selected,
        head,
        access,
        access_budget,
    })
}

fn store_entry(
    rows: &mut super::Rows<'_>,
    doc: &str,
    name: &str,
    previous: Option<Checkpoint>,
    entry: &ChangelogEntry,
) -> Result<()> {
    let head = entry.checkpoint()?;
    verify_chain_to_head(
        &object_id(doc)?,
        previous,
        std::slice::from_ref(entry),
        Some(head),
    )?;
    ensure!(rows.get(name)?.is_none(), "occupied document entry");
    rows.insert(name, entry.canonical_bytes()?.as_slice())?;
    put(
        rows,
        &format!("{doc}/changelog-head"),
        &Head {
            seq: head.seq,
            digest: *head.hash.digest(),
        },
    )
}

impl DocumentLog {
    /// Sign and commit once. The caller must authorize the observed session
    /// host and complete participant set against historical admission evidence.
    /// The gate runs under the write lock, even on retries. Do not reenter.
    pub fn close_session(
        &self,
        session: &Session,
        signer: &SigningKey,
        close: SessionClose<'_>,
        authorize: impl FnOnce(&Session, &str, &[[u8; 32]]) -> bool,
    ) -> Result<ClosedSession> {
        ensure!(
            hex::encode(signer.verifying_key().as_bytes()) == session.host,
            "wrong session signer"
        );
        ensure!(
            close.opened_at <= close.closed_at && close.closed_at <= MAX_INDEX,
            "invalid session time"
        );
        let participants = roster(close.participants)?;
        let tx = self.db.begin_write()?;
        let mut rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, &session.doc, close.ceiling)?;
        ensure!(
            authorize(session, &d.classification, close.participants),
            "close denied"
        );
        let past = history(&rows, &session.doc, &d.classification, Some(session))?;
        let (span, through) = author::verified_span(&rows, session, close.ceiling, &participants)?;
        ensure!(
            through.as_ref() == close.expected_through,
            "stale batch cursor"
        );
        if let Some(prior) = past.selected {
            // A lost reply may be retried after later sessions finish.
            // Accept the original precondition or a verified later point,
            // never a fabricated or rolled-back checkpoint.
            let seq = prior.entry.signed().seq();
            match close.expected_head {
                Some(expected) => {
                    let retained = past
                        .entries
                        .get(usize::try_from(expected.seq)?)
                        .context("missing retained entry")?
                        .checkpoint()?;
                    ensure!(
                        expected.seq >= seq.saturating_sub(1) && retained == expected,
                        "retained changelog head mismatch"
                    );
                }
                None => ensure!(seq == 0, "missing previous changelog head"),
            }
            ensure!(
                prior.record.opened_at == close.opened_at
                    && prior.record.participants == participants
                    && prior.record.op_log == span,
                "conflicting close"
            );
            return Ok(prior);
        }
        ensure!(past.head == close.expected_head, "stale changelog head");
        let record = SessionRecord {
            schema: SCHEMA.into(),
            doc: session.doc.clone(),
            classification: d.classification,
            session: session.session.clone(),
            host: session.host.clone(),
            participants,
            opened_at: close.opened_at,
            closed_at: close.closed_at,
            initial_head: session.initial_head.clone(),
            initial_version: session.initial_version,
            op_log: span,
        };
        let id = object_id(&session.doc)?;
        let draft = match past.entries.last() {
            None => EntryDraft::genesis(id.clone(), ChangeKind::Session, close.closed_at),
            Some(previous) => EntryDraft::after(previous, ChangeKind::Session, close.closed_at)?,
        };
        let entry =
            SignedEntry::sign(draft.with_refs(record.refs()?), signer)?.receive(close.closed_at);
        put(&mut rows, &record_key(session), &record)?;
        store_entry(
            &mut rows,
            &session.doc,
            &entry_key(session, entry.signed().seq()),
            past.head,
            &entry,
        )?;
        drop(rows);
        tx.commit()?;
        Ok(ClosedSession { record, entry })
    }

    /// Recheck the original author signatures and full session chain on read.
    /// The embedding authority must check current membership before calling.
    pub fn session_close(&self, session: &Session, ceiling: &str) -> Result<Option<ClosedSession>> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, &session.doc, ceiling)?;
        let history = history(&rows, &session.doc, &d.classification, Some(session))?;
        if let Some(closed) = &history.selected {
            let (span, _) =
                author::verified_span(&rows, session, ceiling, &closed.record.participants)?;
            ensure!(span == closed.record.op_log, "operation span mismatch");
        }
        Ok(history.selected)
    }

    /// The complete document chain, including both session and merge entries.
    pub fn session_changelog(&self, doc: &str, ceiling: &str) -> Result<Vec<ChangelogEntry>> {
        self.document_changelog(doc, ceiling)
    }

    /// Read and verify the joint session and merge chain beneath the authorized
    /// classification ceiling. Retain the tip independently to detect rollback.
    pub fn document_changelog(&self, doc: &str, ceiling: &str) -> Result<Vec<ChangelogEntry>> {
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let d = access::registered(&rows, doc, ceiling)?;
        Ok(history(&rows, doc, &d.classification, None)?.entries)
    }
}
