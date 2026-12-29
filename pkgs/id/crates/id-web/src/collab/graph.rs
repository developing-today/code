//! Private graph-backed editor host (#32506). No router installs this service.
//!
//! Construct one shared instance per live session. The embedding host pins the
//! full editor implementation and supplies authenticated note/session policy.
//! Storage and editor calls are synchronous. Run them on the host's blocking
//! lane. There is no suspension between durable acceptance and publication.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Result, anyhow, ensure};
use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::{
    Batch, Descriptor, DocumentLog, Session, SignedBatch, Snapshot, Through, snapshot_bytes,
    snapshot_id,
};
use serde_json::Value;
use tokio::sync::{broadcast, watch};

use super::{ContentMode, DocModel, StepSchema, check_steps_in_doc};

pub mod audit;
pub mod carrier;
pub mod catchup;
pub mod directory;
pub mod group;
pub mod presence;

/// Authorization requests presented only to the trusted embedding host.
/// A graph reference, numeric editor client ID or open socket grants no access.
#[derive(Debug)]
pub enum Access<'a> {
    /// Verify note.create, ownership, initial access and exact PM content.
    Create(&'a Value),
    /// Verify the opening note revision, current signed head and session host.
    Open(&'a Session, &'a Snapshot, &'a Snapshot),
    /// Recheck the authenticated reader's current clearance.
    Read(&'a Session, &'a [u8; 32]),
    /// Verify the author's pinned grant and current edit authority.
    Write(&'a Session, &'a Batch),
    /// Reconstruct the author's authority at this position in history.
    Replay(&'a Session, &'a Batch),
    /// Verify the authorized signed revision and its exact content and parent.
    Checkpoint {
        /// Admitted editing session.
        session: &'a Session,
        /// Prior signed revision.
        parent: &'a str,
        /// New signed revision.
        head: &'a str,
        /// Last included operation.
        through: &'a Through,
        /// Whole PM content graph ID.
        snapshot: &'a str,
    },
}

/// Required trusted callbacks. Do not accept a remote editor's fold result.
/// Pin the descriptor's schema and build for both calls. Callbacks must not
/// reenter this service or mutate the log, and must bound editor resources.
pub trait GraphHost: Send + Sync {
    /// Verify access against independently authenticated evidence.
    fn authorize(&self, descriptor: &Descriptor, access: Access<'_>) -> bool;

    /// Check the full node and marks against the pinned editor schema, then
    /// return its canonical `doc.toJSON()`.
    fn canonical(&self, descriptor: &Descriptor, pm: &Value) -> Result<Value>;

    /// Apply the exact signed frame to the supplied authoritative starting
    /// state with the pinned editor. Reject any step the editor cannot apply.
    fn fold(
        &self,
        descriptor: &Descriptor,
        pm: &Value,
        version: u64,
        frame: &[u8],
    ) -> Result<Value>;
}

/// Current server state as of a successfully authorized read.
#[derive(Clone, Debug)]
pub struct View {
    /// Durable checkpoint at or preceding the live state.
    pub checkpoint: Snapshot,
    /// Full live editor state, including any steps after the checkpoint.
    pub pm: Value,
    /// Editor version advances by step count.
    pub version: u64,
    /// Inclusive operation watermark for this session.
    pub through: Option<Through>,
}

/// A committed update, with its original author signature and exact frame.
#[derive(Debug, serde::Serialize)]
pub struct Update {
    /// Verified operation projection.
    pub batch: Batch,
    /// Author-signed payload. Forward the original bytes without re-encoding.
    pub signed: SignedBatch,
}

/// Read side of a subscription. Lag requires a fresh authorized view.
pub struct Reader<'a> {
    document: &'a GraphDocument,
    viewer: [u8; 32],
    updates: broadcast::Receiver<Arc<Update>>,
    termination: watch::Receiver<Option<catchup::EndReason>>,
    closed: bool,
}

impl fmt::Debug for Reader<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reader").finish_non_exhaustive()
    }
}

impl Reader<'_> {
    /// Check liveness again after waiting. Never release a queued update to
    /// a reader whose permission was withdrawn while it was in flight.
    pub async fn recv(&mut self) -> Result<Arc<Update>> {
        ensure!(!self.closed, "resubscribe to document");
        let next = self.receive().await;
        self.closed = next.is_err();
        next
    }

    async fn receive(&mut self) -> Result<Arc<Update>> {
        self.document.readable(&self.viewer)?;
        let update = tokio::select! {
            biased;
            _ = self.termination.changed() => return Err(anyhow!("document session ended")),
            next = self.updates.recv() => next?,
        };
        self.document.readable(&self.viewer)?;
        Ok(update)
    }
}

/// One shared, serialized session over an isolated graph document log.
pub struct GraphDocument {
    log: Arc<DocumentLog>,
    host: Arc<dyn GraphHost>,
    descriptor: Descriptor,
    session: Session,
    opening: Snapshot,
    mode: ContentMode,
    // This private note profile requires the independently trusted collection
    // owner, even if the outer session host would grant broader permissions.
    owner: Option<[u8; 32]>,
    state: Mutex<View>,
    updates: broadcast::Sender<Arc<Update>>,
    presence: presence::Hub,
    termination: watch::Sender<Option<catchup::EndReason>>,
}

impl fmt::Debug for GraphDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphDocument").finish_non_exhaustive()
    }
}

fn mode(descriptor: &Descriptor) -> Result<ContentMode> {
    match descriptor.mode.as_str() {
        "rich" => Ok(ContentMode::Rich),
        "markdown" => Ok(ContentMode::Markdown),
        "plain" => Ok(ContentMode::Plain),
        "raw" => Ok(ContentMode::Raw),
        _ => Err(anyhow!("unsupported editor mode")),
    }
}

fn canonical(host: &dyn GraphHost, descriptor: &Descriptor, pm: &Value) -> Result<()> {
    ensure!(
        pm["type"] == "doc" && host.canonical(descriptor, pm)? == *pm,
        "noncanonical editor state"
    );
    Ok(())
}

fn permitted_author(owner: Option<[u8; 32]>, batch: &Batch) -> bool {
    owner.is_none_or(|key| {
        super::parse_note_hash(&batch.author).is_some_and(|parsed| parsed.as_bytes() == &key)
    })
}

// Verify the projection presented by the atomic writer against the state
// produced by the pinned editor, including the exact signed note revision.
fn matches_editor(
    d: &Descriptor,
    saved: &Snapshot,
    bytes: &[u8],
    expected: &Descriptor,
    head: &str,
    parents: &[String],
    through: Option<&Through>,
    pm: &Value,
) -> Result<()> {
    ensure!(
        d == expected
            && saved.doc == expected.id()?
            && saved.classification == d.classification
            && saved.head == head
            && saved.parents.as_slice() == parents
            && saved.through.as_ref() == through
            && saved.snapshot == snapshot_id(pm)?
            && bytes == snapshot_bytes(pm)?.as_slice(),
        "checkpoint diverged from authorized editor state"
    );
    Ok(())
}

impl GraphDocument {
    /// Authorize and persist a scoped note creation and its verified editor
    /// witness together. Supply the owner from the private collection's
    /// authenticated identity, never from a request or the witness itself.
    pub fn create_witnessed(
        log: &DocumentLog,
        host: &dyn GraphHost,
        descriptor: &Descriptor,
        pm: &Value,
        owner: [u8; 32],
        witness: &NoteWitness,
    ) -> Result<Snapshot> {
        descriptor.id()?;
        mode(descriptor)?;
        let granted = || host.authorize(descriptor, Access::Create(pm));
        ensure!(witness.author()? == owner && granted(), "creation denied");
        canonical(host, descriptor, pm)?;
        log.save_verified(
            descriptor,
            &[],
            None,
            pm,
            witness,
            owner,
            |d, saved, bytes| {
                matches_editor(
                    d,
                    saved,
                    bytes,
                    descriptor,
                    &descriptor.origin,
                    &[],
                    None,
                    pm,
                )?;
                ensure!(granted(), "creation withdrawn");
                Ok(())
            },
        )
    }

    /// Initialize the signed origin and first PM checkpoint. The host must
    /// already have created the note with its scoped access policy. This
    /// projection-only path issues no witness for private collection reads.
    pub fn create(
        log: Arc<DocumentLog>,
        host: Arc<dyn GraphHost>,
        descriptor: Descriptor,
        pm: &Value,
    ) -> Result<Snapshot> {
        descriptor.id()?;
        mode(&descriptor)?;
        let granted = || host.authorize(&descriptor, Access::Create(pm));
        ensure!(granted(), "creation denied");
        canonical(host.as_ref(), &descriptor, pm)?;
        ensure!(granted(), "creation withdrawn");
        log.create(&descriptor, pm)
    }

    /// Restore a session from its admitted opening point. Rebuild the PM
    /// state from verified history and compare the pinned checkpoint at its
    /// exact position, including when additional unsaved operations follow.
    pub fn open(
        log: Arc<DocumentLog>,
        host: Arc<dyn GraphHost>,
        session: Session,
        current_head: &str,
        ceiling: &str,
    ) -> Result<Self> {
        let doc = Self::restore(log, host, session, current_head, ceiling, None)?;
        ensure!(
            doc.log.session_close(&doc.session, ceiling)?.is_none(),
            "session already closed"
        );
        Ok(doc)
    }

    /// Reopen an owner-only session. Require a valid signed note chain for
    /// both the opening checkpoint and current head, then replay the actual
    /// signed frames with the pinned editor before admitting any reader.
    pub fn open_witnessed(
        log: Arc<DocumentLog>,
        host: Arc<dyn GraphHost>,
        session: Session,
        current_head: &str,
        ceiling: &str,
        owner: [u8; 32],
    ) -> Result<Self> {
        let doc = Self::restore(log, host, session, current_head, ceiling, Some(owner))?;
        ensure!(
            doc.log.session_close(&doc.session, ceiling)?.is_none(),
            "session already closed"
        );
        Ok(doc)
    }

    /// Rebuild a closed document for a currently authorized reader.
    /// A replay returns only a verified view. It never installs a writer,
    /// consumer stream or gossip grant for a retired session.
    pub fn replay_closed(
        log: Arc<DocumentLog>,
        host: Arc<dyn GraphHost>,
        session: Session,
        current_head: &str,
        ceiling: &str,
        viewer: [u8; 32],
    ) -> Result<View> {
        let doc = Self::restore(log, host, session, current_head, ceiling, None)?;
        doc.closed_view(current_head, ceiling, viewer)
    }

    /// Replay a closed private note for its independently authenticated
    /// owner. Both checkpoint witnesses and every signed edit must match
    /// that owner. A witness error cannot select the projection-only path.
    pub fn replay_closed_witnessed(
        log: Arc<DocumentLog>,
        host: Arc<dyn GraphHost>,
        session: Session,
        current_head: &str,
        ceiling: &str,
        owner: [u8; 32],
        viewer: [u8; 32],
    ) -> Result<View> {
        ensure!(owner == viewer, "owner required");
        let doc = Self::restore(log, host, session, current_head, ceiling, Some(owner))?;
        doc.closed_view(current_head, ceiling, viewer)
    }

    fn closed_view(&self, current_head: &str, ceiling: &str, viewer: [u8; 32]) -> Result<View> {
        self.readable(&viewer)?;
        let closed = self
            .log
            .session_close(&self.session, ceiling)?
            .ok_or_else(|| anyhow!("missing session close"))?;
        // The fold and the signed close use different read transactions.
        // A final writer could have won in between. Never release a shorter
        // view or substitute another checkpoint for the caller's exact pin.
        let view = self.lock()?.clone();
        ensure!(
            view.checkpoint.head == current_head
                && match (&view.through, &closed.record.op_log) {
                    (None, None) => view.version == closed.record.initial_version,
                    (Some(tip), Some(span)) =>
                        tip.sequence.checked_add(1) == Some(span.count)
                            && tip.operation == id_core::hex::hex_encode(&span.last)
                            && tip.session == closed.record.session
                            && tip.version == view.version,
                    _ => false,
                },
            "replay does not match signed close"
        );
        self.readable(&viewer)?;
        Ok(view)
    }

    fn restore(
        log: Arc<DocumentLog>,
        host: Arc<dyn GraphHost>,
        session: Session,
        current_head: &str,
        ceiling: &str,
        owner: Option<[u8; 32]>,
    ) -> Result<Self> {
        let descriptor = log.descriptor(&session.doc, ceiling)?;
        ensure!(
            owner.is_some() || !log.has_note_witness(&session.doc, ceiling)?,
            "owner pin required"
        );
        let mode = mode(&descriptor)?;
        let snapshot = |head: &str| match owner {
            Some(key) => log.verified_snapshot(&session.doc, Some(head), key, ceiling),
            None => log.snapshot(&session.doc, head, ceiling),
        };
        let (initial, bytes) = snapshot(&session.initial_head)?;
        let mut matched = current_head == session.initial_head;
        let (saved, saved_bytes) = if matched {
            (initial.clone(), Vec::new())
        } else {
            snapshot(current_head)?
        };
        let granted = || host.authorize(&descriptor, Access::Open(&session, &initial, &saved));
        ensure!(granted(), "opening denied");
        let pm = serde_json::from_slice(&bytes)?;
        ensure!(snapshot_bytes(&pm)? == bytes, "noncanonical opening bytes");
        drop(bytes);
        canonical(host.as_ref(), &descriptor, &pm)?;
        let state = View {
            checkpoint: saved.clone(),
            pm,
            version: session.initial_version,
            through: None,
        };
        let batches = log.batches(&session, ceiling)?;
        let document = Self {
            log,
            host: Arc::clone(&host),
            descriptor: descriptor.clone(),
            session: session.clone(),
            opening: initial.clone(),
            mode,
            owner,
            state: Mutex::new(state),
            updates: broadcast::channel(16).0,
            presence: presence::Hub::new(),
            termination: watch::channel(None).0,
        };
        let mut state = document.lock()?;
        for (batch, signed) in batches {
            ensure!(
                permitted_author(owner, &batch)
                    && host.authorize(&descriptor, Access::Replay(&session, &batch)),
                "historical authority missing"
            );
            let (verified, steps, _) = signed.decode()?;
            ensure!(batch == verified, "operation mismatch");
            let pm = document.fold(&state, &batch, &steps, &signed.frame)?;
            advance(&mut state, &batch, pm);
            if !matched && state.through == saved.through {
                ensure!(
                    snapshot_bytes(&state.pm)? == saved_bytes,
                    "checkpoint diverged from editor replay"
                );
                matched = true;
            }
        }
        ensure!(
            owner.is_some() || !document.log.has_note_witness(&session.doc, ceiling)?,
            "owner pin required"
        );
        ensure!(matched && granted(), "unverified session head");
        drop(state);
        Ok(document)
    }

    fn lock(&self) -> Result<MutexGuard<'_, View>> {
        let state = self.state.lock().map_err(|_| anyhow!("reopen document"))?;
        self.running()?;
        Ok(state)
    }

    fn readable(&self, viewer: &[u8; 32]) -> Result<()> {
        self.running()?;
        ensure!(
            self.owner.is_none_or(|owner| &owner == viewer)
                && self
                    .host
                    .authorize(&self.descriptor, Access::Read(&self.session, viewer)),
            "read denied"
        );
        Ok(())
    }

    /// Obtain the authorized view and its following stream under the same
    /// version lock. Supply the viewer from the authenticated host session.
    pub fn subscribe(&self, viewer: [u8; 32]) -> Result<(View, Reader<'_>)> {
        let state = self.lock()?;
        self.readable(&viewer)?;
        Ok((state.clone(), self.reader(viewer)))
    }

    // Call only under the same lock as accept, end_session and checkpoint.
    fn reader(&self, viewer: [u8; 32]) -> Reader<'_> {
        Reader {
            document: self,
            viewer,
            updates: self.updates.subscribe(),
            termination: self.termination.subscribe(),
            closed: false,
        }
    }

    fn fold(&self, state: &View, batch: &Batch, steps: &[Value], frame: &[u8]) -> Result<Value> {
        fold_frame(
            self.host.as_ref(),
            &self.descriptor,
            self.mode,
            state,
            batch,
            steps,
            frame,
        )
    }

    /// Commit one author-signed batch. A retry returns the original receipt
    /// without another broadcast. The receipt is the acknowledgment boundary.
    pub fn accept(&self, signed: &SignedBatch) -> Result<Batch> {
        self.accept_scoped(signed, |_| true)
    }

    // Bind the transport identity and authorization lifetime to the same
    // durable boundary as the author's write permission, including retries.
    fn accept_scoped(
        &self,
        signed: &SignedBatch,
        transport: impl Fn(&Batch) -> bool,
    ) -> Result<Batch> {
        let mut state = self.lock()?;
        let (batch, _, _) = signed.decode()?;
        let authorized = |b: &Batch| {
            transport(b)
                && permitted_author(self.owner, b)
                && self
                    .host
                    .authorize(&self.descriptor, Access::Write(&self.session, b))
        };
        let mut next = None;
        let accepted = self
            .log
            .accept(&self.session, signed, authorized, |steps| {
                let pm = self.fold(&state, &batch, steps, &signed.frame)?;
                ensure!(authorized(&batch), "edit authority withdrawn");
                next = Some(pm);
                Ok(())
            })?;
        if let Some(pm) = next {
            advance(&mut state, &accepted, pm);
            let _ = self.updates.send(Arc::new(Update {
                batch: accepted.clone(),
                signed: signed.clone(),
            }));
        } else {
            ensure!(
                accepted.through().version <= state.version,
                "reopen session"
            );
        }
        Ok(accepted)
    }

    /// Check the save against the live parent and content before writing
    /// any bytes. The caller's hash is a pin, never a source of PM content.
    /// Return the raw digest of `snapshot.snapshot` as the NewVersion hash.
    pub fn checkpoint(
        &self,
        parent: &str,
        head: &str,
        expected_snapshot: &str,
    ) -> Result<Snapshot> {
        ensure!(self.owner.is_none(), "signed note revision required");
        self.save(parent, head, expected_snapshot, None)
    }

    /// Publish a signed revision only at the exact current PM frontier.
    /// The signed content and its parents must also pass the note policy.
    pub fn checkpoint_witnessed(
        &self,
        parent: &str,
        expected_snapshot: &str,
        witness: &NoteWitness,
    ) -> Result<Snapshot> {
        let owner = self.owner.ok_or_else(|| anyhow!("unwitnessed session"))?;
        ensure!(witness.author()? == owner, "revision owner mismatch");
        self.save(
            parent,
            &witness.head(),
            expected_snapshot,
            Some((owner, witness)),
        )
    }

    fn save(
        &self,
        parent: &str,
        head: &str,
        expected_snapshot: &str,
        signed: Option<([u8; 32], &NoteWitness)>,
    ) -> Result<Snapshot> {
        let mut state = self.lock()?;
        let through = state
            .through
            .as_ref()
            .ok_or_else(|| anyhow!("empty session"))?;
        let granted = || {
            self.host.authorize(
                &self.descriptor,
                Access::Checkpoint {
                    session: &self.session,
                    parent,
                    head,
                    through,
                    snapshot: expected_snapshot,
                },
            )
        };
        ensure!(granted(), "checkpoint denied");
        ensure!(
            snapshot_id(&state.pm)? == expected_snapshot,
            "editor hash mismatch"
        );
        let prior = &state.checkpoint;
        let parents = [parent.to_owned()];
        let retry = head == prior.head
            && prior.parents == parents
            && prior.through.as_ref() == Some(through);
        ensure!(
            retry || (prior.head == parent && parent != head),
            "stale checkpoint"
        );
        let saved = if let Some((owner, witness)) = signed {
            self.log.save_verified(
                &self.descriptor,
                &parents,
                Some(through.clone()),
                &state.pm,
                witness,
                owner,
                |d, saved, bytes| {
                    matches_editor(
                        d,
                        saved,
                        bytes,
                        &self.descriptor,
                        head,
                        &parents,
                        Some(through),
                        &state.pm,
                    )?;
                    ensure!(granted(), "checkpoint withdrawn");
                    Ok(())
                },
            )?
        } else if retry {
            return Ok(prior.clone());
        } else {
            self.log.checkpoint(
                &self.session.doc,
                head,
                &parents,
                Some(through.clone()),
                &state.pm,
            )?
        };
        state.checkpoint = saved.clone();
        Ok(saved)
    }
}

// Shared by live admission, local restore and detached audit.
fn fold_frame(
    host: &dyn GraphHost,
    d: &Descriptor,
    editor: ContentMode,
    state: &View,
    batch: &Batch,
    steps: &[Value],
    frame: &[u8],
) -> Result<Value> {
    ensure!(batch.base_version == state.version, "stale editor version");
    let schema = StepSchema::for_mode(editor).ok_or_else(|| anyhow!("editor schema"))?;
    let model = DocModel::from_doc(&state.pm, editor);
    let staged = check_steps_in_doc(schema, &model, steps).map_err(|e| anyhow!("{e}"))?;
    let pm = host.fold(d, &state.pm, state.version, frame)?;
    canonical(host, d, &pm)?;
    ensure!(
        staged.content_size() == DocModel::from_doc(&pm, editor).content_size(),
        "editor position mismatch"
    );
    Ok(pm)
}

fn advance(state: &mut View, batch: &Batch, pm: Value) {
    let through = batch.through();
    state.version = through.version;
    state.through = Some(through);
    state.pm = pm;
}

#[cfg(test)]
mod tests;
