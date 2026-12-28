//! Checkpoint, signed suffix and local live handoff for one authorized
//! document (#32507). The host order here spans author logs. Advertising
//! the whole node's log-sync inventory would cross document ACLs. Use the
//! same sync deadline and read the scoped, verified redb positions instead.
//!
//! Call on the host blocking lane. Reauthorize a transport separately before
//! sending any previously obtained value. A hint, cursor or PM client ID is
//! never an authenticated viewer. Close the carrier on error or timeout.

use std::fmt;
use std::time::Instant;

use anyhow::{Context as _, Result, ensure};
use id_sync::log_sync::SESSION_DEADLINE;
use serde::Serialize;

use super::{Access, Batch, GraphDocument, Reader, Snapshot, Through, Update, permitted_author};

/// Large checkpoints must first be loaded by the verified chunk reader.
pub const MAX_SNAPSHOT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PAGES: usize = 1024;
const PAGE_SIZE: usize = 32;

/// Why this particular host instance has permanently stopped admitting edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    /// The host explicitly ended the session.
    Closed,
    /// The authenticated host or its lease was lost. Do not elect a new host.
    HostLost,
}

/// Client claims about the last completely applied signed operation and its
/// base checkpoint. Both must still resolve on the authenticated host.
#[derive(Debug)]
pub struct Resume<'a> {
    /// Exact previously verified checkpoint.
    pub snapshot: &'a Snapshot,
    /// Last applied operation in this session. Never a previous session's tip.
    pub through: Option<&'a Through>,
}

/// Authorized join. All host intervals use zero-based operation positions
/// with an exclusive upper bound, not PM step versions.
#[derive(Debug, Serialize)]
pub struct Start {
    /// Checkpoint that anchors the local editor.
    pub snapshot: Snapshot,
    /// Exact checkpoint content. Omitted when resuming from a verified copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Vec<u8>>,
    /// First position the editor needs.
    pub start: u64,
    /// First uncommitted position when this request was opened.
    pub end: u64,
    /// Inclusive predecessor of start, if one exists in this session.
    pub through: Option<Through>,
}

/// Contiguous batch range. Later pages may include concurrent edits beyond
/// the initial end. The original signed frames are never reconstructed.
#[derive(Debug, Serialize)]
pub struct Page {
    /// First position in this page.
    pub start: u64,
    /// One past the last position.
    pub end: u64,
    /// At most 32 operations and at most 4 MiB of header + frame bytes.
    pub batches: Vec<Update>,
}

/// A bounded, one-way cursor. Any failed read requires a new admission.
pub struct CatchUp<'a> {
    document: &'a GraphDocument,
    viewer: [u8; 32],
    opened: Instant,
    start: Start,
    after: Option<Through>,
    pages: usize,
    failed: bool,
    reader: Option<Reader<'a>>,
}

impl fmt::Debug for CatchUp<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CatchUp").finish_non_exhaustive()
    }
}

// Only called with positions already verified against a durable signed batch.
fn next(tip: Option<&Through>) -> u64 {
    tip.map_or(0, |t| t.sequence + 1)
}

impl GraphDocument {
    pub(super) fn running(&self) -> Result<()> {
        ensure!(self.end_reason().is_none(), "document session ended");
        Ok(())
    }

    /// Local lifecycle status, independent of advisory discovery hints.
    pub fn end_reason(&self) -> Option<EndReason> {
        *self.termination.borrow()
    }

    /// Stop at the same serialization point as accept, subscription and save.
    /// Wake blocked readers and retain all acknowledged operations on disk.
    pub fn end_session(&self, reason: EndReason) -> Result<()> {
        let _state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(ended) = self.end_reason() {
            ensure!(ended == reason, "session already ended");
        } else {
            let _ = self.termination.send_replace(Some(reason));
        }
        Ok(())
    }

    /// Seal a stopped session at its frozen operation cursor. Recovery may
    /// add earlier participants from independent admission evidence but may
    /// never silently omit an editor seen by this host. The trusted callback
    /// reauthorizes the pinned host and complete historical roster, including
    /// disconnected observers, under the store's write lock.
    pub fn record_session_close(
        &self,
        signer: &ed25519_dalek::SigningKey,
        close: id_store::collab_graph::SessionClose<'_>,
        authorize: impl FnOnce(&id_store::collab_graph::Session, &str, &[[u8; 32]]) -> bool,
    ) -> Result<id_store::collab_graph::ClosedSession> {
        ensure!(
            id_core::hex::hex_encode(signer.verifying_key().as_bytes()) == self.session.host,
            "wrong session host"
        );
        let joined = self.closed_participants()?;
        ensure!(
            joined
                .iter()
                .all(|member| close.participants.contains(member)),
            "incomplete admission history"
        );
        let through = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("reopen document"))?
            .through
            .clone();
        ensure!(
            close.expected_through == through.as_ref(),
            "wrong final operation"
        );
        self.log
            .close_session(&self.session, signer, close, authorize)
    }

    fn historical(&self, batch: &Batch) -> bool {
        permitted_author(self.owner, batch)
            && self
                .host
                .authorize(&self.descriptor, Access::Replay(&self.session, batch))
    }

    /// Authenticate the initial snapshot and resume boundary before releasing
    /// metadata or any bytes. Reader permissions are checked again per page.
    pub fn catch_up(&self, viewer: [u8; 32], resume: Option<Resume<'_>>) -> Result<CatchUp<'_>> {
        self.begin_catch_up(viewer, resume, None)
    }

    /// Recheck a resolved, independently authenticated route against the
    /// live position while taking the catch-up boundary. A peer can publish
    /// between directory lookup and admission. Never let a stale hint open
    /// a different session or silently advance the agreed starting head.
    /// A matching route grants no access on its own.
    pub fn catch_up_routed(
        &self,
        viewer: [u8; 32],
        resume: Option<Resume<'_>>,
        target: &super::directory::Target,
    ) -> Result<CatchUp<'_>> {
        self.begin_catch_up(viewer, resume, Some(target))
    }

    fn begin_catch_up(
        &self,
        viewer: [u8; 32],
        resume: Option<Resume<'_>>,
        target: Option<&super::directory::Target>,
    ) -> Result<CatchUp<'_>> {
        let opened = Instant::now();
        let state = self.lock()?;
        self.readable(&viewer)?;
        if let Some(route) = target {
            let head = state
                .through
                .as_ref()
                .map_or(&self.session.initial_head, |tip| &tip.operation);
            ensure!(
                route.doc == self.session.doc
                    && route.session == self.session.session
                    && id_core::hex::hex_encode(&route.host) == self.session.host
                    && route.head == *head,
                "stale graph session route"
            );
        }
        let ceiling = &self.descriptor.classification;
        let snapshot = resume.as_ref().map_or(&state.checkpoint, |r| r.snapshot);
        // Unsigned projection-only profiles can vouch for the two checkpoints
        // actually checked by this host. Older pins require an admitted owner
        // witness. Never accept arbitrary stored projections as editor proof.
        ensure!(
            self.owner.is_some() || snapshot == &self.opening || snapshot == &state.checkpoint,
            "unknown editor checkpoint"
        );
        let minimum = self
            .log
            .resume_checkpoint(&self.session, ceiling, snapshot, self.owner)?;
        let after = match resume.as_ref() {
            Some(r) => r.through,
            None => minimum.as_ref(),
        };
        if let Some(first) = &minimum {
            ensure!(
                after.is_some_and(|last| last.sequence >= first.sequence),
                "cursor precedes checkpoint"
            );
        }
        self.log.batch_range(
            &self.session,
            ceiling,
            after,
            state.through.as_ref(),
            0,
            |batch| self.historical(batch),
        )?;
        let bytes = if resume.is_some() {
            None
        } else {
            ensure!(
                snapshot.bytes <= MAX_SNAPSHOT_BYTES,
                "load checkpoint in verified chunks"
            );
            let (saved, bytes) = self
                .log
                .snapshot(&self.session.doc, &snapshot.head, ceiling)?;
            ensure!(&saved == snapshot, "checkpoint changed");
            Some(bytes)
        };
        self.readable(&viewer)?;
        ensure!(
            opened.elapsed() < SESSION_DEADLINE,
            "document catch-up timeout"
        );
        let start = Start {
            snapshot: snapshot.clone(),
            bytes,
            start: next(after),
            end: next(state.through.as_ref()),
            through: after.cloned(),
        };
        Ok(CatchUp {
            document: self,
            viewer,
            opened,
            start,
            after: after.cloned(),
            pages: 0,
            failed: false,
            reader: None,
        })
    }
}

impl<'a> CatchUp<'a> {
    /// Already authorized opening result. Send promptly after admission.
    #[must_use]
    pub fn start(&self) -> &Start {
        &self.start
    }

    fn check(&self) -> Result<()> {
        ensure!(
            !self.failed && self.opened.elapsed() < SESSION_DEADLINE,
            "rejoin document"
        );
        self.document.readable(&self.viewer)
    }

    /// Read a bounded range or install a subscription and return None. A
    /// lagged or interrupted consumer can resume at its last applied batch.
    pub fn next_page(&mut self) -> Result<Option<Page>> {
        let result = self.page();
        self.failed |= result.is_err();
        result
    }

    fn page(&mut self) -> Result<Option<Page>> {
        self.check()?;
        ensure!(self.reader.is_none(), "subscription already installed");
        let doc = self.document;
        let state = doc.lock()?;
        self.check()?;
        let tip = state.through.as_ref();
        let start = next(self.after.as_ref());
        ensure!(
            self.pages < MAX_PAGES || start == next(tip),
            "resume document catch-up"
        );
        let pairs = doc.log.batch_range(
            &doc.session,
            &doc.descriptor.classification,
            self.after.as_ref(),
            tip,
            PAGE_SIZE,
            |batch| doc.historical(batch),
        )?;
        self.check()?;
        if pairs.is_empty() {
            ensure!(start == next(tip), "incomplete document range");
            // No accept can interleave between observing the durable tip and
            // subscribing. Even the first edit after this unlock is queued.
            self.reader = Some(doc.reader(self.viewer));
            return Ok(None);
        }
        let end = pairs.last().context("missing document page")?.0.through();
        self.after = Some(end);
        self.pages += 1;
        Ok(Some(Page {
            start,
            end: next(self.after.as_ref()),
            batches: pairs
                .into_iter()
                .map(|(batch, signed)| Update { batch, signed })
                .collect(),
        }))
    }

    /// Consume the cursor only after the final page. Delivery continues on
    /// the existing reader with the same authorization and lag semantics.
    pub fn into_live(self) -> Result<Reader<'a>> {
        self.check()?;
        self.reader.context("document catch-up not complete")
    }
}
