//! Documents, tags and other local events, signed and admitted into the event store from one
//! node (P6.7c).
//!
//! `id doc` and `id claim` act through [`LocalEvents`]. Each action signs one event with the node's
//! key, names every other author's head as its `after`, and ingests the event through the fixed
//! `id/events` admission pipeline before the store applies it.
//! So these events are signed, unlike the group log's (P6.7a), which trusts the caller's name.
//!
//! The CLI opens one store directory, named by `--event-store`, and nodes on one machine that
//! share the directory see each other's events, as they share the group log. Between machines,
//! `id serve` moves the events: it shares this store with the `/id-range-sync/1` range-sync sessions
//! in [`crate::event_sync`], so a revision one node signs into its store is in the sync set the
//! next session carries to a peer (#792).
//!
//! The store is held through [`SharedEventStore`], not by value: the store directory is
//! single-opener, so every seam that reads the node's graph must read the one opened store.
//! [`LocalEvents::shared_store`] hands out a clone of the handle, which is what lets
//! `id serve` build the chained-relay gate's graph frontier over the same store this
//! type writes (#5534).
//!
//! The reads walk every applied event, which is fine for the CLI and is not an index. The document
//! and tag rules are the ones in [`id_store::documents`] and [`id_store::tag_claims`].

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use p2panda_core::{Hash, SigningKey};

use crate::admission::{EVENTS_DOMAIN, EventsAdmission, EventsAdmissionOutcome};
use crate::event_store::{Block, BlockKind, BlockLookup, EventStore, Ingest, StoreError};
use crate::local_claims::LocalClaims;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::ContentId;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_store::admission::{
    DurableEpochReauthorizer, FilePolicyEpochSource, OperationId, PolicyEpochError,
    PolicyEpochSource, Reauthorizer,
};
use id_store::chain::{ChainExt, Event, MAX_AFTER, sign};
use id_store::chat::{CHAT_MESSAGE_KIND, ChatMessage, ChatRecord, SendRate};
use id_store::chat_anchor::{AnchorProjection, CHAT_ANCHOR_KIND, ChatAnchor, project_anchors};
use id_store::documents::{DOCUMENT_KIND, DocumentRef, REMOVAL_KIND};
use id_store::identity::pseudonym;
use id_store::identity::{IDENTITY_KIND, is_identity_kind};
use id_store::notes::{
    AppliedNote, CREATE_KIND as NOTE_CREATE_KIND, NoteAccess, NoteFoldError, NoteOp, NoteRecord,
    REVISE_KIND as NOTE_REVISE_KIND, SET_ACCESS_KIND as NOTE_SET_ACCESS_KIND, check_note_op,
    fold_notes,
};
use id_store::search::{Hit, ValueMatch, search_store};
use id_store::store_traits::SharedEventStore;
use id_store::store_traits::TraitStoreError;
use id_store::tag_claims::{
    CLEAR_KIND, Claim, LocalClaim, MAX_CLEAR_CLAIMS, SET_KIND, TagOp, TagScope, check_op,
};

mod discussions;
mod navigation;
mod talk;
mod talk_binding;
mod threads;

pub use discussions::{DiscussionDraft, DiscussionError, DiscussionPost, discussion_target};
pub use navigation::LEGACY_RECEIPT;
pub use talk::{NOT_VISIBLE as OBJECT_NOT_VISIBLE, TalkEntry};
pub use talk_binding::ObjectTalk;
pub use threads::{AcceptedThreadProposal, SentThreadStep};

/// The directory the event store lives in, under the data directory, unless `--event-store` names
/// another.
pub const DIR_NAME: &str = "events";

/// One event that is part of a document's history, as the CLI lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// The `document.put` that makes the document. Its ID is the document's.
    Document {
        /// The event's ID.
        id: Hash,
        /// The key that signed it.
        author: AuthorKey,
        /// The content the event names.
        document: DocumentRef,
    },
    /// A `tag.set` on `subject`.
    Set {
        /// The event's ID, which is the claim's.
        id: Hash,
        /// The key that signed it.
        author: AuthorKey,
        /// The event the claim is about.
        subject: Hash,
        /// The tag name.
        name: String,
        /// The tag value, if any.
        value: Option<String>,
    },
    /// A `tag.clear` that names the claims it removes.
    Clear {
        /// The event's ID.
        id: Hash,
        /// The key that signed it.
        author: AuthorKey,
        /// The claims it names.
        claims: Vec<Hash>,
    },
    /// A `note.create`: the note it establishes. Its ID is the note's stable ID.
    NoteCreate {
        /// The event's ID, which is also the note's ID.
        id: Hash,
        /// The key that signed it.
        author: AuthorKey,
        /// The note's first content.
        content: DocumentRef,
    },
    /// A `note.revise` of the note it names.
    NoteRevise {
        /// The event's ID, which is the revision's ID.
        id: Hash,
        /// The key that signed it.
        author: AuthorKey,
        /// The note's stable ID.
        note: Hash,
        /// The revision's content.
        content: DocumentRef,
        /// The revisions this one builds on.
        parents: Vec<Hash>,
        /// The proposal this revision accepts, when it is an accepting
        /// edit (#7849).
        proposal: Option<Hash>,
    },
    /// A `note.set_access` of the note it names (#16717): the note's access
    /// policy, carried in the log so the policy replicates with the note.
    NoteSetAccess {
        /// The event's ID.
        id: Hash,
        /// The key that signed it.
        author: AuthorKey,
        /// The note's stable ID.
        note: Hash,
        /// The access policy the event sets.
        access: NoteAccess,
        /// The policy events this one supersedes.
        parents: Vec<Hash>,
    },
    /// A `document.remove` of the document it names.
    Remove {
        /// The event's ID.
        id: Hash,
        /// The key that signed it.
        author: AuthorKey,
        /// The document it removes.
        document: Hash,
    },
}

impl Entry {
    /// The event's ID.
    #[must_use]
    pub const fn id(&self) -> Hash {
        match self {
            Self::Document { id, .. }
            | Self::Set { id, .. }
            | Self::Clear { id, .. }
            | Self::NoteCreate { id, .. }
            | Self::NoteRevise { id, .. }
            | Self::NoteSetAccess { id, .. }
            | Self::Remove { id, .. } => *id,
        }
    }

    /// The key that signed the event.
    #[must_use]
    pub const fn author(&self) -> AuthorKey {
        match self {
            Self::Document { author, .. }
            | Self::Set { author, .. }
            | Self::Clear { author, .. }
            | Self::NoteCreate { author, .. }
            | Self::NoteRevise { author, .. }
            | Self::NoteSetAccess { author, .. }
            | Self::Remove { author, .. } => *author,
        }
    }

    /// The event's kind, as its header names it.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Document { .. } => DOCUMENT_KIND,
            Self::Set { .. } => SET_KIND,
            Self::Clear { .. } => CLEAR_KIND,
            Self::NoteCreate { .. } => NOTE_CREATE_KIND,
            Self::NoteRevise { .. } => NOTE_REVISE_KIND,
            Self::NoteSetAccess { .. } => NOTE_SET_ACCESS_KIND,
            Self::Remove { .. } => REMOVAL_KIND,
        }
    }
}

/// The latest applied event of one author: the head of its chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// The author.
    pub author: AuthorKey,
    /// The author's last applied event.
    pub event: Hash,
    /// That event's sequence number, counted from 0.
    pub seq: u64,
}

/// A published document: its `document.put`'s ID, the reference that event names, and the IDs of
/// the tag claims set with it, in the order the tags were given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    /// The document's ID: the `document.put` event's ID.
    pub id: Hash,
    /// The content the document names.
    pub document: DocumentRef,
    /// The IDs of the claims set with the document, one per tag.
    pub claims: Vec<Hash>,
}

/// Every applied event's entry by ID, and every applied event's parents by ID.
type Log = (HashMap<Hash, Entry>, HashMap<Hash, Vec<Hash>>);

/// Folds store note events while quarantining malformed remote revisions.
///
/// Unknown/foreign-parent revisions are removed first. If the remaining same-note graph is
/// cyclic, remove a revision identified by the strict fold and repeat so its dependents are
/// quarantined too; unrelated healthy notes remain readable. Policy events fold by the same
/// discipline: one naming an unknown note or a parent outside its note's policy chain is
/// removed by the same retain, and a forged policy event — one its author held no Admin to
/// sign — is quarantined by the fold-error arm below, so one bad policy event cannot disable
/// the healthy notes either. (The strict [`fold_notes`] still refuses a forged policy event
/// outright; quarantine is this store projection's choice, so a poisoned remote log degrades
/// to its healthy notes instead of none.)
fn fold_remote_notes(
    mut applied: Vec<AppliedNote>,
) -> std::result::Result<Vec<NoteRecord>, NoteFoldError> {
    loop {
        let owners: HashMap<Hash, Hash> = applied
            .iter()
            .map(|event| match &event.op {
                NoteOp::Create { .. } => (event.id, event.id),
                NoteOp::Revise { note, .. } => (event.id, *note),
                NoteOp::SetAccess { note, .. } => (event.id, *note),
            })
            .collect();
        let before = applied.len();
        applied.retain(|event| match &event.op {
            NoteOp::Create { .. } => true,
            NoteOp::Revise { note, parents, .. } => {
                owners.get(note) == Some(note)
                    && parents
                        .iter()
                        .all(|parent| owners.get(parent) == Some(note))
            }
            NoteOp::SetAccess { note, parents, .. } => {
                owners.get(note) == Some(note)
                    && parents
                        .iter()
                        .all(|parent| owners.get(parent) == Some(note))
            }
        });
        if applied.len() != before {
            continue;
        }

        match fold_notes(&applied) {
            Err(NoteFoldError::CyclicParent { revision, .. }) => {
                applied.retain(|event| event.id != revision);
            }
            Err(NoteFoldError::UnauthorizedPolicy { event, .. }) => {
                applied.retain(|held| held.id != event);
            }
            Err(NoteFoldError::PolicyParentNotPolicy { event, .. }) => {
                applied.retain(|held| held.id != event);
            }
            result => return result,
        }
    }
}

/// The local producer's durable admission pipeline and its bound identity context.
struct LocalProducerAdmission {
    events: EventsAdmission,
    context: AdmissionContext,
    signer_id: String,
}

impl std::fmt::Debug for LocalProducerAdmission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalProducerAdmission")
            .field("context", &self.context)
            .field("signer_id", &self.signer_id)
            .finish_non_exhaustive()
    }
}

struct LocalKeyReauthorizer {
    signer_id: String,
}

impl Reauthorizer for LocalKeyReauthorizer {
    fn policy_epoch(&self) -> u64 {
        1
    }

    fn reauthorize(
        &self,
        receipt: &AdmissionReceipt,
        context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        if receipt.signer_id() == self.signer_id
            && context.principal() == self.signer_id
            && receipt.tenant_scope() == context.tenant_scope()
        {
            Ok(())
        } else {
            Err(AdmissionRejection::Policy {
                problem: "local producer identity or tenant scope changed before commit".to_owned(),
            })
        }
    }
}

impl LocalProducerAdmission {
    fn open(dir: &Path, key: &SigningKey) -> Result<Self> {
        let public_key = *key.verifying_key().as_bytes();
        let signer_id = pseudonym(&public_key);
        let tenant_scope = format!("local:{signer_id}");
        let context = AdmissionContext::new(signer_id.clone(), tenant_scope, "admission:write")?;

        let mut directory = StaticSignerDirectory::new();
        directory.register(signer_id.clone(), public_key);
        let gate = AdmissionGate::new(
            GatePolicy::admitting([EVENTS_DOMAIN.to_owned()]),
            directory,
            ScopeBindingAuthorizer,
        );

        let admission_dir = dir.join("local-admission");
        std::fs::create_dir_all(&admission_dir)
            .with_context(|| format!("create {}", admission_dir.display()))?;
        let epoch_source = FilePolicyEpochSource::new(admission_dir.join("admission-policy-epoch"));
        match epoch_source.current_epoch() {
            Ok(_) => {}
            Err(PolicyEpochError::Missing) => {
                epoch_source.advance_to(1)?;
            }
            Err(error) => return Err(error.into()),
        }
        let reauthorizer = DurableEpochReauthorizer::new(
            epoch_source,
            LocalKeyReauthorizer {
                signer_id: signer_id.clone(),
            },
        );
        let events = EventsAdmission::durable(&admission_dir, gate, Arc::new(reauthorizer));

        Ok(Self {
            events,
            context,
            signer_id,
        })
    }
}

/// The event store and the key the node signs its events with.
///
/// The store is held through the shared handle ([`SharedEventStore`]):
/// clones handed out by [`LocalEvents::shared_store`] read and ingest
/// the same store, which is the only store this node opens — the store
/// directory admits one opener, so a second seam cannot open its own.
#[derive(Debug)]
pub struct LocalEvents {
    store: SharedEventStore<EventStore>,
    /// The node's own local-only claims (#1793): never signed, never synced.
    local: LocalClaims,
    key: SigningKey,
    admission: LocalProducerAdmission,
    /// Send-rate admission for this node's own chat sends (#3950).
    chat_rate: SendRate,
}

impl LocalEvents {
    /// Opens the store in `dir`, creating it if it does not exist. Events are signed with `key`.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be opened, for example while another process has it open.
    pub fn open(dir: &Path, key: SigningKey) -> Result<Self> {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let store = EventStore::open(dir, WaitingLimits::default(), now_ms())?;
        let local = LocalClaims::open(dir).context("open the local claim store")?;
        let admission = LocalProducerAdmission::open(dir, &key)?;
        Ok(Self {
            store: SharedEventStore::new(store),
            local,
            key,
            admission,
            chat_rate: SendRate::default(),
        })
    }

    /// A clone of the handle on this node's store: the same store every
    /// method here reads and writes, behind the shared lock. This is
    /// the seam `id serve` builds the chained-relay gate's graph
    /// frontier from (#5534) — the frontier authorizes from the
    /// membership state this node has actually accepted, because there
    /// is only the one store behind both.
    #[must_use]
    pub fn shared_store(&self) -> SharedEventStore<EventStore> {
        self.store.clone()
    }

    /// Runs `op` against the store under its read lock. The store's own
    /// error is preserved; a poisoned lock (a holder panicked with the
    /// store) is reported the way the sync seam reports it.
    fn read_store<T>(&self, op: impl FnOnce(&EventStore) -> Result<T, StoreError>) -> Result<T> {
        match self.store.read(|store| Ok(op(store))) {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(error.into()),
            Err(_poisoned) => Err(anyhow!("the event store lock is poisoned")),
        }
    }

    /// Runs `op` against the store under its write lock, preserving the store error and reporting
    /// lock poisoning through the same `anyhow` boundary as [`Self::read_store`].
    fn write_store<T>(
        &self,
        op: impl FnOnce(&mut EventStore) -> Result<T, StoreError>,
    ) -> Result<T> {
        match self.store.write(|store| Ok(op(store))) {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(error.into()),
            Err(_poisoned) => Err(anyhow!("the event store lock is poisoned")),
        }
    }

    /// Signs a local event into its fixed `id/events` carrier and admits it before the store
    /// commit. The stable operation ID is the signed event ID, so a retry resolves through the
    /// durable ledger instead of executing the commit step a second time.
    /// The signed carrier envelope [`LocalEvents::admit_local_event`] wraps
    /// `event` in, built without admitting anything: the same body, payload
    /// and signature the admission path produces for this event.
    fn envelope_for(&self, event: &Event) -> Result<Envelope> {
        let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &event.bytes)?;
        let payload_length = u64::try_from(event.bytes.len())?;
        let envelope_body = Body {
            domain: EVENTS_DOMAIN.to_owned(),
            context: self.admission.context.tenant_scope().to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: self.admission.signer_id.clone(),
            key: *self.key.verifying_key().as_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length,
        };
        let carrier_key = ed25519_dalek::SigningKey::from_bytes(self.key.as_bytes());
        Ok(Envelope::sign(
            envelope_body,
            event.bytes.clone(),
            &carrier_key,
        )?)
    }

    fn admit_local_event(&self, event: &Event, body: Option<&[u8]>) -> Result<Hash> {
        self.admit_local_event_with_talk_body_material(event, body, None)
    }

    fn admit_local_event_with_talk_body_material(
        &self,
        event: &Event,
        body: Option<&[u8]>,
        talk_material: Option<(&ContentId, &[u8])>,
    ) -> Result<Hash> {
        if body.is_none() && talk_material.is_some() {
            bail!("talk body material requires an event body");
        }
        let envelope = self.envelope_for(event)?;
        let operation_id = OperationId::new(format!("local-event-{}", event.id.to_hex()))?;

        let mut rejection = None;
        let outcome = match self.store.write(|store| {
            let outcome = match (body, talk_material) {
                (Some(body), Some((commitment, material))) => {
                    self.admission.events.admit_with_talk_body_material(
                        store,
                        operation_id,
                        &envelope,
                        body,
                        commitment,
                        material,
                        &self.admission.context,
                        now_ms(),
                    )
                },
                (None, Some(_)) => unreachable!("validated before entering the store"),
                (body, None) => self.admission.events.admit_with_body(
                    store,
                    operation_id,
                    &envelope,
                    body,
                    &self.admission.context,
                    now_ms(),
                ),
            };
            outcome.map_err(|error| {
                rejection = Some(error.to_string());
                TraitStoreError::Unsupported("local producer admission refused")
            })
        }) {
            Ok(outcome) => outcome,
            Err(error) => {
                if let Some(rejection) = rejection {
                    bail!("local event admission failed: {rejection}");
                }
                return Err(error.into());
            }
        };

        match outcome {
            EventsAdmissionOutcome::Committed {
                ingest: Ingest::Accepted { id, .. },
                ..
            } if id == event.id => Ok(id),
            EventsAdmissionOutcome::Committed { ingest, .. } => {
                bail!("the store did not apply admitted local event: {ingest:?}");
            }
            EventsAdmissionOutcome::AlreadyCommitted { .. } => {
                if self.read_store(|store| store.event_applied(&event.id))? {
                    Ok(event.id)
                } else {
                    bail!(
                        "the admission ledger says the local event committed, but readback is absent"
                    );
                }
            }
        }
    }

    /// The blob references in this node's event store, for the blob gate's index
    /// (`EventStore::document_references`).
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails.
    pub fn document_references(
        &self,
    ) -> Result<Vec<(iroh_blobs::Hash, Option<p2panda_core::Hash>)>> {
        self.read_store(|store| store.document_references())
    }

    /// Runs one range-sync session over `conn` against this node's store: the session
    /// [`crate::event_store::sync::sync_over_shared`] drives, with this store as its sync set.
    /// `initiator` is the side that dialed. Every event that arrives is decided by the
    /// store's own ingest, so a tampered or unsigned event is refused, never applied.
    ///
    /// # Errors
    ///
    /// Returns an error if the peer breaks the protocol, the session passes `deadline`,
    /// `gate` refuses the peer, or the store fails.
    pub async fn sync_session(
        &mut self,
        conn: &iroh::endpoint::Connection,
        initiator: bool,
        deadline: std::time::Duration,
        gate: &crate::pull_policy::PullGate,
    ) -> Result<crate::event_store::sync::Outcome> {
        // The session runs over the shared handle's `RangeStore`
        // seam, which locks the store per step and never across an
        // await — so a session no longer blocks the node's other
        // store users behind its network waits, and this future
        // stays `Send` for the serve router's protocol handler.
        crate::event_store::sync::sync_over_shared(
            &mut self.store,
            conn,
            initiator,
            crate::event_store::range::Params::default(),
            now_ms(),
            deadline,
            gate,
        )
        .await
    }

    /// The account the node's events are signed as.
    #[must_use]
    pub fn author(&self) -> AuthorKey {
        *self.key.verifying_key().as_bytes()
    }

    /// Reclaims caller-declared live-class bytes under `policy`, the
    /// node's retention path for #2036 design §4.6 (#5534): the same
    /// store every other seam here writes through, so the pass sees
    /// exactly what the node has applied. Durable kinds, checkpoints
    /// and each author's retained recent history are never touched
    /// (see [`crate::event_store::CompactionPolicy`]); a compacted
    /// event keeps its presence, applied verdict and causal edges as
    /// a residue. Returns how many events lost their bytes.
    ///
    /// The policy is the caller's channel/session retention
    /// declaration: `live_kinds` names the event kinds this node
    /// treats as bounded-retention (for the chat channel family,
    /// `chat.message.v1`), and `retain_recent` is how many of each
    /// author's most recent applied events are always kept. The
    /// default policy declares no live kinds, so it reclaims nothing
    /// — retention is opt-in, never inferred from the event kind.
    ///
    /// # Errors
    ///
    /// Fails if the store is unusable or the compaction write fails;
    /// in that case the store is unchanged (the pass is one
    /// transaction).
    pub fn compact(&mut self, policy: &crate::event_store::CompactionPolicy) -> Result<usize> {
        self.write_store(|store| store.compact(policy))
    }

    /// Publishes this node's identity event if its log has none (#160, Option A).
    ///
    /// The identity event is a kind-only signed event whose ID is the node's user subject
    /// for tags and aliases. It is published at most once per log: when one already exists,
    /// this returns `None`. Resolution never waits for one — a log without an identity
    /// event resolves its subject from its earliest event instead (Option B), so a store
    /// that cannot take the event (a forked chain, a refusal) is reported to the caller and
    /// never blocks startup.
    ///
    /// # Errors
    ///
    /// Returns a store error if the node's chain cannot be read, or the refusal the store
    /// gives for the identity event itself.
    pub fn ensure_identity_event(&mut self) -> Result<Option<Hash>> {
        let author = self.author();
        let chain = self
            .read_store(|store| store.chain(&author))?
            .unwrap_or_default();
        for seq in 0..chain.next_seq {
            if let Some(event) = self.read_store(|store| store.event(&author, seq))? {
                if is_identity_kind(&event.header.extensions.kind) {
                    return Ok(None);
                }
            }
        }
        let id = self.record(IDENTITY_KIND, None, None, None, None, None, None, None, &[])?;
        Ok(Some(id))
    }

    /// Adds `block` to the operator block list (#2245), replacing any row
    /// that names the same kind and value. The enforcement seams
    /// (`id::abuse`, `id::blob_gate`, [`crate::pull_policy`])
    /// read the list live, so a block lands on the next check.
    ///
    /// # Errors
    ///
    /// Fails if the block row cannot be written.
    pub fn add_block(&self, block: &Block) -> Result<()> {
        self.read_store(|store| store.add_block(block))
            .context("add the operator block row")
    }

    /// Removes the operator block naming (`kind`, `value`), returning
    /// whether a row was removed (#2245).
    ///
    /// # Errors
    ///
    /// Fails if the block row cannot be removed.
    pub fn remove_block(&self, kind: BlockKind, value: &[u8]) -> Result<bool> {
        self.read_store(|store| store.remove_block(kind, value))
            .context("remove the operator block row")
    }

    /// Every operator block row, expired ones included, in (kind, value)
    /// order (#2245).
    ///
    /// # Errors
    ///
    /// Fails if the block rows cannot be read.
    pub fn blocks(&self) -> Result<Vec<Block>> {
        self.read_store(|store| store.blocks())
            .context("read the operator block rows")
    }

    /// Whether (`kind`, `value`) is blocked right now, judged against the
    /// wall clock exactly as the enforcement seams judge it (#2245).
    /// Reads go through [`crate::event_store::BlockList`], the same trait
    /// `id::abuse`, `id::blob_gate` and [`crate::pull_policy`]
    /// consult, so a web-written row and an enforced row are one row.
    #[must_use]
    pub fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        crate::event_store::BlockList::is_blocked(&self.store, kind, value)
    }

    /// The distinguishing form of [`LocalEvents::is_blocked`] (#8750):
    /// a failed lookup is preserved as
    /// [`BlockLookup::Indeterminate`] for the operator surfaces,
    /// instead of erased to "not blocked".
    #[must_use]
    pub fn lookup_block(&self, kind: BlockKind, value: &[u8]) -> BlockLookup {
        crate::event_store::BlockList::lookup(&self.store, kind, value)
    }

    /// Publishes `content` as a document of `media_type`, with a tag for each of `tags`. The event
    /// names the content by its BLAKE3 hash and size. The bytes are not kept here: they are a blob.
    /// Every tag is checked before anything is recorded, so a bad tag records nothing.
    ///
    /// # Errors
    ///
    /// Fails if the media type or a tag is refused, or the store cannot record the events.
    pub fn publish(
        &mut self,
        media_type: &str,
        content: &[u8],
        tags: &[(String, Option<String>)],
    ) -> Result<Published> {
        let document = DocumentRef::for_bytes(media_type, content)?;
        let mut seen = HashSet::with_capacity(tags.len());
        for (name, value) in tags {
            check_tag(name, value.as_deref())?;
            if !seen.insert((name, value)) {
                bail!("a publish names the same tag twice");
            }
        }
        let id = self.record(
            DOCUMENT_KIND,
            None,
            None,
            Some(document.clone()),
            None,
            None,
            None,
            None,
            &[],
        )?;
        let mut claims = Vec::with_capacity(tags.len());
        for (name, value) in tags {
            claims.push(self.set_tag(id, name, value.as_deref())?);
        }
        Ok(Published {
            id,
            document,
            claims,
        })
    }

    /// The bytes one [`LocalEvents::publish`] of `content` would add to the
    /// store's directory, projected before anything is written: the signed
    /// carrier envelope of the document event and of each tag-claim event
    /// the publish would record, exactly as the admission path encodes
    /// them, plus the content bytes the document names. Callers enforcing
    /// a storage budget refuse a publish whose projected post-save size
    /// would cross the budget instead of discovering the overrun after
    /// the write (#23571). The projection builds and signs the very
    /// events the publish would record, against the current chain, and
    /// mutates nothing.
    ///
    /// # Errors
    ///
    /// Fails exactly where the publish itself would fail before recording
    /// anything: a refused media type or tag, a duplicated tag, or a
    /// store read that cannot be completed.
    pub fn publish_projected_bytes(
        &self,
        media_type: &str,
        content: &[u8],
        tags: &[(String, Option<String>)],
    ) -> Result<u64> {
        let document = DocumentRef::for_bytes(media_type, content)?;
        let mut seen = HashSet::with_capacity(tags.len());
        for (name, value) in tags {
            check_tag(name, value.as_deref())?;
            if !seen.insert((name, value)) {
                bail!("a publish names the same tag twice");
            }
        }
        let after = self.bounded_after(&[])?;
        let author = self.author();
        let chain = self
            .read_store(|store| store.chain(&author))?
            .unwrap_or_default();
        let mut seq = chain.next_seq;
        let mut backlink = chain.head;
        let mut total = u64::try_from(content.len())?;
        let document_event = self.build_event_at(
            after.clone(),
            seq,
            backlink,
            DOCUMENT_KIND,
            None,
            None,
            Some(document),
            None,
            None,
            None,
            None,
        )?;
        total = total.saturating_add(u64::try_from(
            self.envelope_for(&document_event)?.canonical_bytes()?.len(),
        )?);
        seq += 1;
        backlink = Some(document_event.id);
        for (name, value) in tags {
            let op = TagOp::Set {
                subject: document_event.id,
                name: name.clone(),
                value: value.clone(),
            };
            let claim_event = self.build_event_at(
                after.clone(),
                seq,
                backlink,
                SET_KIND,
                None,
                Some(op),
                None,
                None,
                None,
                None,
                None,
            )?;
            total = total.saturating_add(u64::try_from(
                self.envelope_for(&claim_event)?.canonical_bytes()?.len(),
            )?);
            seq += 1;
            backlink = Some(claim_event.id);
        }
        Ok(total)
    }

    /// Sends `message` as a `chat.message.v1` event in the channel `group`, and returns
    /// the event's ID.
    ///
    /// Admission is refused before anything is signed when the node's key is not a member
    /// of the group under its policy ([`EventStore::roster`]), and when the node's sends
    /// inside the trailing rate window already number the configured maximum
    /// ([`SendRate`], the world-chat starting configuration of 50 per 10 seconds, #3950).
    ///
    /// # Errors
    ///
    /// Fails if the message is refused by [`ChatMessage::check`], the node is not a
    /// member, the send rate is exhausted, or the store cannot record the event.
    pub fn send_chat(&mut self, group: Hash, message: ChatMessage) -> Result<Hash> {
        self.send_chat_after(group, message, &[])
    }

    fn send_chat_after(
        &mut self,
        group: Hash,
        message: ChatMessage,
        required: &[Hash],
    ) -> Result<Hash> {
        message.check()?;
        let author = self.author();
        if !self
            .read_store(|store| store.roster(&group))?
            .contains(&author)
        {
            bail!(
                "the node's key is not a member of the channel group, so its chat write is refused at admission"
            );
        }
        if !self.chat_rate.admit(now_ms()) {
            bail!(
                "the chat send rate is exhausted: at most {} messages in {} ms",
                id_store::chat::SEND_RATE_MAX,
                id_store::chat::SEND_RATE_WINDOW_MS
            );
        }
        self.record(
            CHAT_MESSAGE_KIND,
            Some(group),
            None,
            None,
            None,
            None,
            Some(message),
            None,
            required,
        )
    }

    /// Sends `anchor` as a `chat.anchor.v1` event in the conversation `group`, and
    /// returns the event's ID.
    ///
    /// Admission is refused before anything is signed when the anchor's operation is
    /// malformed, or when the node's key is not a member of the group under its policy.
    /// The detailed binding-authority rules belong to #5871; this admission keeps the
    /// v1 channel-membership rule that every chat-family write already uses.
    ///
    /// # Errors
    ///
    /// Fails if the anchor is refused by [`ChatAnchor::check`], the node is not a
    /// member, or the store cannot record the event.
    pub fn send_anchor(&mut self, group: Hash, anchor: ChatAnchor) -> Result<Hash> {
        anchor.check()?;
        let author = self.author();
        if !self
            .read_store(|store| store.roster(&group))?
            .contains(&author)
        {
            bail!(
                "the node's key is not a member of the channel group, so its anchor write is refused at admission"
            );
        }
        self.record(
            CHAT_ANCHOR_KIND,
            Some(group),
            None,
            None,
            None,
            None,
            None,
            Some(anchor),
            &[],
        )
    }

    /// The folded anchor projection of `group` as this node may see it: the store's
    /// read, gated on this node's membership and cut by the group's history policy.
    ///
    /// # Errors
    ///
    /// Fails if the node is not a member of the group, or the store cannot be read.
    pub fn anchor_projection(&self, group: Hash) -> Result<AnchorProjection> {
        let records = self.read_store(|store| store.anchor_records(&group, &self.author()))?;
        Ok(project_anchors(records))
    }

    /// The chat timeline of `group` as this node may see it: the store's read, gated on
    /// this node's membership and cut by the group's history policy (see
    /// [`EventStore::chat_timeline`]).
    ///
    /// # Errors
    ///
    /// Fails if the node is not a member of the group, or the store cannot be read.
    pub fn chat_timeline(&self, group: Hash) -> Result<Vec<ChatRecord>> {
        Ok(self.read_store(|store| store.chat_timeline(&group, &self.author()))?)
    }

    /// Sets the tag `name` on `subject`, with `value` if given. The new claim's ID is the event's.
    ///
    /// The claim is shared: it is signed into the event store and published to peers, exactly as
    /// before scopes existed. Use [`LocalEvents::set_tag_scoped`] to choose the scope.
    ///
    /// # Errors
    ///
    /// Fails if the name or value is refused, or the store cannot record the event.
    pub fn set_tag(&mut self, subject: Hash, name: &str, value: Option<&str>) -> Result<Hash> {
        self.set_tag_scoped(subject, name, value, TagScope::Shared)
    }

    /// Sets the tag `name` on `subject`, with `value` if given, at the chosen `scope` (#1793).
    ///
    /// A [`TagScope::Shared`] claim is a signed `tag.set` event, exactly as [`LocalEvents::set_tag`]
    /// records it, and its ID is the event's. A [`TagScope::Local`] claim is never signed and never
    /// enters the event store, so it never reaches another node; its ID is derived from its content
    /// ([`id_store::tag_claims::LocalClaim::id_for`]). Both kinds are returned by
    /// [`LocalEvents::tags_on`], [`LocalEvents::search`] and [`LocalEvents::review_tags`], each
    /// carrying its scope.
    ///
    /// # Errors
    ///
    /// Fails if the name or value is refused, or the store cannot record the event (shared) or
    /// write the local claim file (local).
    pub fn set_tag_scoped(
        &mut self,
        subject: Hash,
        name: &str,
        value: Option<&str>,
        scope: TagScope,
    ) -> Result<Hash> {
        match scope {
            TagScope::Local => Ok(self.local.set(&self.author(), subject, name, value)?),
            TagScope::Shared => {
                let op = TagOp::Set {
                    subject,
                    name: name.to_owned(),
                    value: value.map(str::to_owned),
                };
                self.record(SET_KIND, None, Some(op), None, None, None, None, None, &[])
            }
        }
    }

    /// Changes the scope of every live claim named `name` on `subject` that this node authored.
    ///
    /// Moving a claim to [`TagScope::Local`] records a local claim and then clears the shared one;
    /// moving it to [`TagScope::Shared`] records a shared claim and then removes the local one. The
    /// claim keeps its name and value, so the move changes only where it lives. Claims authored by
    /// another node are not touched: this node cannot rewrite another node's signed claim, and a
    /// local claim is this node's own by construction.
    ///
    /// Returns the number of claims moved.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read or written, or the local claim file cannot be written.
    pub fn set_tag_scope(&mut self, subject: Hash, name: &str, scope: TagScope) -> Result<usize> {
        let me = self.author();
        let mut moved = 0;
        let shared: Vec<Claim> = self
            .read_store(|store| store.tag_claims())?
            .into_iter()
            .filter(|claim| claim.subject == subject && claim.name == name && claim.author == me)
            .collect();
        match scope {
            TagScope::Local => {
                for claim in &shared {
                    self.local
                        .set(&me, subject, &claim.name, claim.value.as_deref())?;
                    moved += 1;
                }
                if !shared.is_empty() {
                    self.clear_claim_ids(&shared.iter().map(|claim| claim.id).collect::<Vec<_>>())?;
                }
            }
            TagScope::Shared => {
                let local = self.local.on_subject(&subject);
                for claim in local
                    .iter()
                    .filter(|claim| claim.name == name && claim.author == me)
                {
                    self.set_tag(subject, &claim.name, claim.value.as_deref())?;
                    moved += 1;
                }
                if moved > 0 {
                    self.local.clear(&me, subject, name)?;
                }
            }
        }
        Ok(moved)
    }

    /// Clears only the named claim IDs, in batches that fit the wire limit. Used by scope moves
    /// so changing this node's scope cannot accidentally clear another author's claims with the
    /// same name.
    fn clear_claim_ids(&mut self, claims: &[Hash]) -> Result<()> {
        let author = self.author();
        let required: Vec<Hash> = self
            .frontier()?
            .into_iter()
            .find(|head| head.author == author)
            .map(|head| vec![head.event])
            .unwrap_or_default();
        for group in claims.chunks(MAX_CLEAR_CLAIMS) {
            self.record(
                CLEAR_KIND,
                None,
                Some(TagOp::Clear {
                    claims: group.to_vec(),
                }),
                None,
                None,
                None,
                None,
                None,
                &required,
            )?;
        }
        Ok(())
    }

    /// Clears every live claim named `name` on `subject`, whoever set it, by recording
    /// `tag.clear` markers naming them. Nothing to clear is an error. A marker hides a claim
    /// in the default view only when this node's key authored the claim or is an admin of the
    /// group owning the subject (#2090); the markers are recorded either way.
    ///
    /// One `tag.clear` event names at most [`MAX_CLEAR_CLAIMS`] claims, so a name with more live
    /// claims than that is cleared by several events, in the order [`EventStore::tag_claims`]
    /// returns the claims. The returned count is the total cleared across all of those events,
    /// and the returned ID is the final event's — the one whose recording completes the clear.
    ///
    /// The events are append-only: if recording one of them fails, the ones already recorded
    /// stay, the error is returned, and calling this again clears what is left.
    ///
    /// A claim is removed only when it sits in the clear's causal past, so each sub-clear
    /// names the current head of every author whose claims it names as a required head of
    /// its `after` frontier (see [`LocalEvents::bounded_after`]). When the claims span more
    /// authors than the frontier cap ([`MAX_AFTER`]) or more claims than one clear may name
    /// ([`MAX_CLEAR_CLAIMS`]), the clear is split: several `tag.clear` events are recorded,
    /// partitioning the claims by author into groups that fit both caps, in author order.
    /// The returned count is the total across all sub-clears, and the returned event ID is
    /// the last sub-clear's -- the one after which every named claim is cleared.
    ///
    /// # Errors
    ///
    /// Fails if no live claim matches, or the store cannot record an event.
    pub fn clear_tag(&mut self, subject: Hash, name: &str) -> Result<(usize, Hash)> {
        // Local claims are this node's own and are removed from the local store; shared claims
        // are cleared by `tag.clear` events, as before (#1793).
        let local_ids: Vec<Hash> = self
            .local
            .on_subject(&subject)
            .into_iter()
            .filter(|claim| claim.name == name)
            .map(|claim| claim.id)
            .collect();
        let removed_local = self.local.clear(&self.author(), subject, name)?;
        let claims: Vec<Claim> = self
            .read_store(|store| store.tag_claims())?
            .into_iter()
            .filter(|claim| claim.subject == subject && claim.name == name)
            .collect();
        if claims.is_empty() {
            if removed_local > 0 {
                // Nothing shared to clear: the local claims are gone, and the last local claim's
                // ID stands in for the event ID a shared clear would have returned.
                let last = local_ids.last().copied().unwrap_or(subject);
                return Ok((removed_local, last));
            }
            bail!("no live claim on {} is named {name}", subject.to_hex());
        }
        let count = claims.len() + removed_local;
        // The current head of each author, for the required tier of each sub-clear.
        let heads: HashMap<AuthorKey, Hash> = self
            .frontier()?
            .into_iter()
            .map(|head| (head.author, head.event))
            .collect();
        // Partition the claims by author into groups fitting both caps, in author order.
        let mut by_author: HashMap<AuthorKey, Vec<Claim>> = HashMap::new();
        for claim in claims {
            by_author.entry(claim.author).or_default().push(claim);
        }
        let mut authors: Vec<AuthorKey> = by_author.keys().copied().collect();
        authors.sort_unstable();
        let mut groups: Vec<Vec<Claim>> = Vec::new();
        let mut group: Vec<Claim> = Vec::new();
        let mut group_authors = 0usize;
        for author in authors {
            let authored = by_author.remove(&author).unwrap_or_default();
            // One author alone can hold more claims than a single clear may
            // name (#1720), so pack each author's claims in cap-sized segments.
            for segment in authored.chunks(MAX_CLEAR_CLAIMS) {
                if !group.is_empty()
                    && (group_authors == MAX_AFTER
                        || group.len() + segment.len() > MAX_CLEAR_CLAIMS)
                {
                    groups.push(std::mem::take(&mut group));
                    group_authors = 0;
                }
                group_authors += 1;
                group.extend(segment.iter().cloned());
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
        let mut last = None;
        for group in groups {
            let mut required: Vec<Hash> = Vec::new();
            let mut seen: HashSet<AuthorKey> = HashSet::new();
            for claim in &group {
                if seen.insert(claim.author) {
                    if let Some(head) = heads.get(&claim.author) {
                        required.push(*head);
                    }
                }
            }
            let ids: Vec<Hash> = group.iter().map(|claim| claim.id).collect();
            last = Some(self.record(
                CLEAR_KIND,
                None,
                Some(TagOp::Clear { claims: ids }),
                None,
                None,
                None,
                None,
                None,
                &required,
            )?);
        }
        let event = last.context("a clear with claims records at least one event")?;
        Ok((count, event))
    }

    /// The live claims on `subject` in the default view, sorted by claim ID.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read.
    pub fn tags_on(&self, subject: Hash) -> Result<Vec<Claim>> {
        let mut claims: Vec<Claim> = self
            .read_store(|store| store.tag_claims())?
            .into_iter()
            .filter(|claim| claim.subject == subject)
            .collect();
        claims.extend(
            self.local
                .on_subject(&subject)
                .iter()
                .map(LocalClaim::as_claim),
        );
        claims.sort_by_key(|claim| *claim.id.as_bytes());
        Ok(claims)
    }

    /// Every live claim this node can see — shared and local — for the review listing (#1793),
    /// sorted by scope then claim ID, so the local-only claims are reviewable on their own.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read.
    pub fn review_tags(&self) -> Result<Vec<Claim>> {
        let mut claims = self.read_store(|store| store.tag_claims())?;
        claims.extend(self.local.claims().iter().map(LocalClaim::as_claim));
        claims.sort_by_key(|claim| (claim.scope == TagScope::Local, *claim.id.as_bytes()));
        Ok(claims)
    }

    /// The live claims that match `name`, and `value` if given, as [`id_store::search`] returns them.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read.
    pub fn search(&self, name: &str, value: Option<&str>) -> Result<Vec<Hit>> {
        let matching = value.map_or(ValueMatch::Any, ValueMatch::Exact);
        let mut hits = self.read_store(|store| search_store(store, name, matching))?;
        // Local claims are this node's own, so they are part of this node's search answer (#1793).
        // They are folded in per subject, so a subject with both kinds reports one hit.
        for claim in self.local.matching(name, value) {
            let entry = claim.as_claim();
            match hits.iter_mut().find(|hit| hit.subject == claim.subject) {
                Some(hit) => hit.claims.push(entry),
                None => hits.push(Hit {
                    subject: claim.subject,
                    claims: vec![entry],
                }),
            }
        }
        Ok(hits)
    }

    /// Creates a note with `content` as its first content. The returned ID is the note's
    /// stable ID: the `note.create` event's ID. The bytes are not kept here: they are a
    /// blob, named by the content reference the event carries.
    ///
    /// # Errors
    ///
    /// Fails if the media type is refused, or the store cannot record the event.
    pub fn create_note(&mut self, media_type: &str, content: &[u8]) -> Result<Hash> {
        let content = DocumentRef::for_bytes(media_type, content)?;
        let op = NoteOp::Create { content };
        check_note_op(NOTE_CREATE_KIND, &op)?;
        self.record(
            NOTE_CREATE_KIND,
            None,
            None,
            None,
            None,
            Some(op),
            None,
            None,
            &[],
        )
    }

    /// Adds one revision with `content` to the note `note`, building on `parents`. The
    /// parents must be revisions of that note already in the store; naming two heads is
    /// an explicit merge. The new revision's ID is returned.
    ///
    /// # Errors
    ///
    /// Fails if the note is not in the store, a parent is not a revision of it, the
    /// operation breaks a note rule, or the store cannot record the event.
    pub fn revise_note(
        &mut self,
        note: Hash,
        media_type: &str,
        content: &[u8],
        parents: &[Hash],
    ) -> Result<Hash> {
        self.accept_proposal(note, media_type, content, parents, None)
    }

    /// Adds one revision to the note `note`, as [`Self::revise_note`] does, that
    /// cites `proposal` when it is `Some`: the signed accepting edit a thread
    /// fold reads to mark that proposal accepted (#7849). The citation is only
    /// a claim; the thread fold decides whether it counts, against the
    /// proposal's object and the object's authority.
    ///
    /// # Errors
    ///
    /// As for [`Self::revise_note`].
    pub fn accept_proposal(
        &mut self,
        note: Hash,
        media_type: &str,
        content: &[u8],
        parents: &[Hash],
        proposal: Option<Hash>,
    ) -> Result<Hash> {
        let record = self.note_history(note)?;
        for parent in parents {
            if record.revision(*parent).is_none() {
                bail!(
                    "{} is not a revision of note {}",
                    parent.to_hex(),
                    note.to_hex()
                );
            }
        }
        // Reserve the parent authors' current heads in the new event's
        // `after` frontier (PR #3908 Codex P2): past the frontier cap, a
        // parent author omitted from `after` breaks dependency closure --
        // a receiver could apply this revision before its note or parents
        // arrive and then fail its note queries with UnknownNote or
        // UnknownParent. `tag.clear` already reserves claim authors' heads
        // the same way.
        let parent_authors: HashSet<AuthorKey> = parents
            .iter()
            .filter_map(|parent| record.revision(*parent))
            .map(|revision| revision.author)
            .collect();
        let required: Vec<Hash> = self
            .frontier()?
            .into_iter()
            .filter(|head| parent_authors.contains(&head.author))
            .map(|head| head.event)
            .collect();
        let content = DocumentRef::for_bytes(media_type, content)?;
        let op = NoteOp::Revise {
            note,
            content,
            parents: parents.to_vec(),
            proposal,
        };
        check_note_op(NOTE_REVISE_KIND, &op)?;
        self.record(
            NOTE_REVISE_KIND,
            None,
            None,
            None,
            None,
            Some(op),
            None,
            None,
            &required,
        )
    }

    /// Every note in the store, in note ID order, each with its revisions and heads.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read, or its note events do not fold.
    pub fn notes(&self) -> Result<Vec<NoteRecord>> {
        let (entries, _) = self.log()?;
        let applied: Vec<AppliedNote> = entries
            .values()
            .filter_map(|entry| match entry {
                Entry::NoteCreate {
                    id,
                    author,
                    content,
                } => Some(AppliedNote {
                    id: *id,
                    author: *author,
                    op: NoteOp::Create {
                        content: content.clone(),
                    },
                }),
                Entry::NoteRevise {
                    id,
                    author,
                    note,
                    content,
                    parents,
                    proposal,
                } => Some(AppliedNote {
                    id: *id,
                    author: *author,
                    op: NoteOp::Revise {
                        note: *note,
                        content: content.clone(),
                        parents: parents.clone(),
                        proposal: *proposal,
                    },
                }),
                Entry::NoteSetAccess {
                    id,
                    author,
                    note,
                    access,
                    parents,
                } => Some(AppliedNote {
                    id: *id,
                    author: *author,
                    op: NoteOp::SetAccess {
                        note: *note,
                        access: access.clone(),
                        parents: parents.clone(),
                    },
                }),
                _ => None,
            })
            .collect();
        // Ingest checks only a revision's shape, not whether its note graph
        // can be folded. Quarantine invalid remote revisions so one bad event
        // cannot disable notes(), note_history(), or revise_note() for the
        // healthy notes in this store. The events stay in the store.
        Ok(fold_remote_notes(applied)?)
    }

    /// The note `note`: its revisions in ID order and its current heads.
    ///
    /// # Errors
    ///
    /// Fails if `note` is not the ID of a `note.create` in the store, or the store
    /// cannot be read.
    pub fn note_history(&self, note: Hash) -> Result<NoteRecord> {
        self.notes()?
            .into_iter()
            .find(|record| record.id == note)
            .with_context(|| {
                format!(
                    "{} is not a note: no note.create has that event ID",
                    note.to_hex()
                )
            })
    }

    /// The head of each author's chain, in author order.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read.
    pub fn frontier(&self) -> Result<Vec<Head>> {
        Ok(self
            .read_store(|store| store.chains())?
            .into_iter()
            .filter_map(|(author, chain)| {
                chain.head.map(|event| Head {
                    author,
                    event,
                    seq: u64::from(chain.next_seq).saturating_sub(1),
                })
            })
            .collect())
    }

    /// The events on `document` other than its `document.put`: the tags set on it, the clears of
    /// those tags, and any removal. They are in causal order.
    ///
    /// # Errors
    ///
    /// Fails if `document` is not a document, or the store cannot be read.
    pub fn events_on(&self, document: Hash) -> Result<Vec<Entry>> {
        Ok(self
            .history(document)?
            .into_iter()
            .filter(|entry| !matches!(entry, Entry::Document { .. }))
            .collect())
    }

    /// The document's events in causal order: its `document.put` first, then the events of
    /// [`LocalEvents::events_on`]. Each event comes after the events it names as its causes.
    ///
    /// # Errors
    ///
    /// Fails if `document` is not the ID of a `document.put`, or the store cannot be read.
    pub fn history(&self, document: Hash) -> Result<Vec<Entry>> {
        let (entries, parents) = self.log()?;
        if !matches!(entries.get(&document), Some(Entry::Document { .. })) {
            bail!(
                "{} is not a document: no document.put has that event ID",
                document.to_hex()
            );
        }
        let order = causal_order(&parents);
        // The claims set on this document. A clear of any of them belongs to the document too.
        let claims_on: HashSet<Hash> = order
            .iter()
            .filter_map(|id| match entries.get(id) {
                Some(Entry::Set { subject, .. }) if *subject == document => Some(*id),
                _ => None,
            })
            .collect();
        Ok(order
            .iter()
            .filter_map(|id| entries.get(id))
            .filter(|entry| match entry {
                Entry::Document { id, .. } => *id == document,
                Entry::Set { subject, .. } => *subject == document,
                Entry::Clear { claims, .. } => claims.iter().any(|claim| claims_on.contains(claim)),
                Entry::Remove {
                    document: removed, ..
                } => *removed == document,
                Entry::NoteCreate { .. } | Entry::NoteRevise { .. } => false,
                Entry::NoteSetAccess { .. } => false,
            })
            .cloned()
            .collect())
    }

    /// Every applied event: its entry if it is a document or tag event, and its parents, which are
    /// its `after` and its backlink.
    fn log(&self) -> Result<Log> {
        // One read lock for the whole walk, so the entries and their
        // parents come from one snapshot of the store.
        let applied = self.read_store(|store| {
            let mut events = Vec::new();
            for (author, _) in store.chains()? {
                events.extend(store.applied_events(&author, None, None, usize::MAX)?);
            }
            Ok(events)
        })?;
        let mut entries = HashMap::new();
        let mut parents = HashMap::new();
        for event in &applied {
            parents.insert(event.id, parents_of(event));
            if let Some(entry) = entry_of(event) {
                entries.insert(event.id, entry);
            }
        }
        Ok((entries, parents))
    }

    /// The heads of the other authors, which a new event names as its `after`. The node's own head
    /// is the new event's backlink, so it is not named twice.
    fn other_heads(&self) -> Result<Vec<Hash>> {
        let author = self.author();
        Ok(self
            .frontier()?
            .into_iter()
            .filter(|head| head.author != author)
            .map(|head| head.event)
            .collect())
    }

    /// The `after` frontier for a new event: a dependency frontier, not an author census
    /// (#1736). `after` is capped at [`MAX_AFTER`] hashes by the wire format, and events naming
    /// more are refused by every existing node, so the frontier must fit the cap no matter how
    /// many authors the store holds.
    ///
    /// When every other author's head fits (the common case), all of them are named, in
    /// frontier order, exactly as before. Past the cap, the frontier is built in two tiers:
    /// first the `required` heads -- for a `tag.clear`, the current head of each author of a
    /// named claim, because a claim is removed only when it sits in the clear's causal past,
    /// which the author's head in `after` guarantees through that author's backlink chain --
    /// then the remaining slots fill with the other authors' heads in frontier order.
    /// Heads past the cap are simply not named: the events they head stay in the store, and
    /// naming a head is about causal past, not about membership, so a later event loses
    /// nothing but the claim of having seen them.
    fn bounded_after(&self, required: &[Hash]) -> Result<Vec<Hash>> {
        let heads = self.other_heads()?;
        if heads.len() <= MAX_AFTER {
            return Ok(heads);
        }
        let current: HashSet<Hash> = heads.iter().copied().collect();
        let mut after: Vec<Hash> = Vec::with_capacity(MAX_AFTER);
        let mut named: HashSet<Hash> = HashSet::new();
        for head in required {
            if after.len() == MAX_AFTER {
                break;
            }
            if current.contains(head) && named.insert(*head) {
                after.push(*head);
            }
        }
        for head in heads {
            if after.len() == MAX_AFTER {
                break;
            }
            if named.insert(head) {
                after.push(head);
            }
        }
        Ok(after)
    }

    /// Signs one event with the node's key, after a bounded frontier of the other authors'
    /// heads (see [`LocalEvents::bounded_after`]), and ingests it. `required` names heads the
    /// frontier must include when it is capped; most kinds require none, a `tag.clear`
    /// requires its claim authors' heads, and a `note.revise` its parent authors' heads.
    /// The store must apply it, or the call fails.
    fn record(
        &mut self,
        kind: &str,
        group: Option<Hash>,
        tag: Option<TagOp>,
        document: Option<DocumentRef>,
        removes: Option<Hash>,
        note: Option<NoteOp>,
        chat: Option<ChatMessage>,
        anchor: Option<ChatAnchor>,
        required: &[Hash],
    ) -> Result<Hash> {
        let event = self.build_event(
            kind, group, tag, document, removes, note, chat, anchor, required,
        )?;
        self.admit_local_event(&event, None)
    }

    /// Builds and signs the event [`LocalEvents::record`] would admit,
    /// without admitting it: the chain state and the `after` frontier are
    /// read exactly as the record path reads them.
    #[allow(clippy::too_many_arguments)]
    fn build_event(
        &self,
        kind: &str,
        group: Option<Hash>,
        tag: Option<TagOp>,
        document: Option<DocumentRef>,
        removes: Option<Hash>,
        note: Option<NoteOp>,
        chat: Option<ChatMessage>,
        anchor: Option<ChatAnchor>,
        required: &[Hash],
    ) -> Result<Event> {
        let author = self.author();
        let after = self.bounded_after(required)?;
        let chain = self
            .read_store(|store| store.chain(&author))?
            .unwrap_or_default();
        self.build_event_at(
            after,
            chain.next_seq,
            chain.head,
            kind,
            group,
            tag,
            document,
            removes,
            note,
            chat,
            anchor,
        )
    }

    /// Signs one event at an explicit chain position, with an explicit
    /// `after` frontier: the shared construction behind
    /// [`LocalEvents::build_event`] and the publish projection, so a
    /// projected event is byte-identical to the recorded one.
    #[allow(clippy::too_many_arguments)]
    fn build_event_at(
        &self,
        after: Vec<Hash>,
        seq: p2panda_core::SeqNum,
        backlink: Option<Hash>,
        kind: &str,
        group: Option<Hash>,
        tag: Option<TagOp>,
        document: Option<DocumentRef>,
        removes: Option<Hash>,
        note: Option<NoteOp>,
        chat: Option<ChatMessage>,
        anchor: Option<ChatAnchor>,
    ) -> Result<Event> {
        let ext = ChainExt {
            kind: kind.to_owned(),
            group,
            after,
            tag,
            document,
            removes,
            note,
            link: None,
            checkpoint: None,
            rotation: None,
            chat,
            anchor,
            thread: None,
        };
        Ok(sign(&self.key, seq, backlink, None, ext)?)
    }
}

/// Checks a tag's name and value as the store will, before anything is signed. The subject is not
/// part of the check, so a placeholder stands in for it.
fn check_tag(name: &str, value: Option<&str>) -> Result<()> {
    let op = TagOp::Set {
        subject: Hash::from_bytes([0; 32]),
        name: name.to_owned(),
        value: value.map(str::to_owned),
    };
    check_op(SET_KIND, &op)?;
    Ok(())
}

/// The entry of a document or tag event, or `None` for any other event.
fn entry_of(event: &Event) -> Option<Entry> {
    let id = event.id;
    let author = *event.header.verifying_key.as_bytes();
    let ext = &event.header.extensions;
    match (
        ext.kind.as_str(),
        &ext.tag,
        &ext.document,
        ext.removes,
        &ext.note,
    ) {
        (DOCUMENT_KIND, _, Some(document), _, _) => Some(Entry::Document {
            id,
            author,
            document: document.clone(),
        }),
        (NOTE_CREATE_KIND, _, _, _, Some(NoteOp::Create { content })) => Some(Entry::NoteCreate {
            id,
            author,
            content: content.clone(),
        }),
        (
            NOTE_REVISE_KIND,
            _,
            _,
            _,
            Some(NoteOp::Revise {
                note,
                content,
                parents,
                proposal,
            }),
        ) => Some(Entry::NoteRevise {
            id,
            author,
            note: *note,
            content: content.clone(),
            parents: parents.clone(),
            proposal: *proposal,
        }),
        (
            NOTE_SET_ACCESS_KIND,
            _,
            _,
            _,
            Some(NoteOp::SetAccess {
                note,
                access,
                parents,
            }),
        ) => Some(Entry::NoteSetAccess {
            id,
            author,
            note: *note,
            access: access.clone(),
            parents: parents.clone(),
        }),
        (
            SET_KIND,
            Some(TagOp::Set {
                subject,
                name,
                value,
                ..
            }),
            _,
            _,
            _,
        ) => Some(Entry::Set {
            id,
            author,
            subject: *subject,
            name: name.clone(),
            value: value.clone(),
        }),
        (CLEAR_KIND, Some(TagOp::Clear { claims }), _, _, _) => Some(Entry::Clear {
            id,
            author,
            claims: claims.clone(),
        }),
        (REMOVAL_KIND, _, _, Some(document), _) => Some(Entry::Remove {
            id,
            author,
            document,
        }),
        _ => None,
    }
}

/// The events an event names as its causes: its `after` hashes and its backlink.
fn parents_of(event: &Event) -> Vec<Hash> {
    let mut named = event.header.extensions.after.clone();
    named.extend(event.header.backlink);
    named
}

/// Every event, each after the events it names. The walk starts from the lowest ID and visits
/// parents in ID order, so the order is the same whatever order the events were stored in.
fn causal_order(parents: &HashMap<Hash, Vec<Hash>>) -> Vec<Hash> {
    let mut roots: Vec<Hash> = parents.keys().copied().collect();
    roots.sort_by_key(|id| *id.as_bytes());
    let mut visited: HashSet<Hash> = HashSet::new();
    let mut order = Vec::with_capacity(parents.len());
    for root in roots {
        let mut stack = vec![(root, false)];
        while let Some((id, expanded)) = stack.pop() {
            if expanded {
                order.push(id);
                continue;
            }
            if !visited.insert(id) {
                continue;
            }
            stack.push((id, true));
            let mut named = parents.get(&id).cloned().unwrap_or_default();
            named.sort_by_key(|parent| *parent.as_bytes());
            // Pushed in reverse, so the lowest ID is popped, and so expanded, first.
            for parent in named.into_iter().rev() {
                if !visited.contains(&parent) {
                    stack.push((parent, false));
                }
            }
        }
    }
    order
}

/// The wall clock in milliseconds, for the store's waiting limits.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn id(byte: u8) -> Hash {
        Hash::from_bytes([byte; 32])
    }

    fn key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    #[test]
    fn local_record_persists_admission_before_commit() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut events = LocalEvents::open(dir.path(), key(42)).unwrap();

        events.create_note("text/plain", b"admitted note").unwrap();

        let ledger = std::fs::read(dir.path().join("local-admission/admission-ledger")).unwrap();
        assert!(
            !ledger.is_empty(),
            "the local producer must persist its admission record before commit"
        );
    }

    /// Opens a one-shot node for foreign author `byte` in the shared store
    /// and has it set one claim named `name` on `subject`.
    fn foreign_claim(dir: &Path, byte: u8, subject: Hash, name: &str) {
        let mut events = LocalEvents::open(dir, key(byte)).unwrap();
        events.set_tag(subject, name, Some("x")).unwrap();
    }

    #[test]
    fn test_record_still_works_with_more_authors_than_the_after_cap() {
        // Regression for #1736: with 33+ other authors in the store, the
        // uncapped frontier made every record() fail validation, so the
        // node could never write again.
        for foreign in [33u8, 100] {
            let dir = tempfile::TempDir::new().unwrap();
            let subject = id(200);
            for byte in 1..=foreign {
                foreign_claim(dir.path(), byte, subject, "topic");
            }
            let mut events = LocalEvents::open(dir.path(), key(0)).unwrap();
            let published = events.publish("text/plain", b"hello", &[]).unwrap();
            events.set_tag(published.id, "topic", Some("mine")).unwrap();
            let (cleared, _) = events.clear_tag(published.id, "topic").unwrap();
            assert_eq!(cleared, 1);
        }
    }

    #[test]
    fn test_reopened_writer_preserves_backlink_at_the_after_boundary() {
        // The v1 after cap trims dependency names, not stored author heads.
        // The writer's own latest event must survive separately as its backlink.
        for foreign in [32u8, 33] {
            let dir = tempfile::TempDir::new().unwrap();
            for byte in 1..=foreign {
                foreign_claim(dir.path(), byte, id(200), "topic");
            }
            let mut writer = LocalEvents::open(dir.path(), key(0)).unwrap();
            let first = writer.create_note("text/plain", b"first").unwrap();
            let author = writer.author();
            let before: Vec<_> = writer
                .frontier()
                .unwrap()
                .into_iter()
                .filter(|head| head.author != author)
                .collect();
            assert_eq!(before.len(), usize::from(foreign));
            let expected: Vec<_> = before
                .iter()
                .take(MAX_AFTER)
                .map(|head| head.event)
                .collect();
            drop(writer);

            let mut writer = LocalEvents::open(dir.path(), key(0)).unwrap();
            let second = writer.create_note("text/plain", b"second").unwrap();
            let applied = writer
                .read_store(|store| store.applied_events(&author, None, None, usize::MAX))
                .unwrap();
            let event = applied.iter().find(|event| event.id == second).unwrap();
            assert_eq!(event.header.backlink, Some(first));
            assert_eq!(event.header.extensions.after, expected);
            assert!(!event.header.extensions.after.contains(&first));
            let frontier = writer.frontier().unwrap();
            assert!(
                frontier
                    .iter()
                    .any(|head| head.author == author && head.event == second)
            );
            assert_eq!(
                frontier
                    .into_iter()
                    .filter(|head| head.author != author)
                    .collect::<Vec<_>>(),
                before
            );
        }
    }

    #[test]
    fn test_clear_spanning_more_authors_than_the_cap_clears_exactly_its_claims() {
        // Regression for #1736: 40 authors hold a claim named "topic" on the
        // subject -- more distinct authors than MAX_AFTER, so the clear must
        // split by author. The markers name exactly those claims, and each
        // named claim sits in its marker's causal past, which is what removes
        // a claim in the fold (id_store::tag_claims). A claim with a different
        // name on the same subject, and a same-name claim on a different
        // subject, are named by no marker.
        //
        // The view the claims are read through is role-aware (#2090, the
        // owner decision on #185): the default view hides a claim only when
        // the marker's poster is the claim's author or an admin of the group
        // owning the subject. The clearing node here (key 0) is neither, and
        // the subject has no owning group, so its markers do not hide the
        // claims in tags_on -- the naming and causal-past assertions are the
        // part #1736 broke, and they are what this test pins.
        let dir = tempfile::TempDir::new().unwrap();
        let subject = id(201);
        let other_subject = id(202);
        for byte in 1..=40u8 {
            foreign_claim(dir.path(), byte, subject, "topic");
        }
        foreign_claim(dir.path(), 1, subject, "other");
        foreign_claim(dir.path(), 2, other_subject, "topic");
        let mut events = LocalEvents::open(dir.path(), key(0)).unwrap();
        let (cleared, _) = events.clear_tag(subject, "topic").unwrap();
        assert_eq!(cleared, 40);

        let (entries, parents) = events.log().unwrap();
        let mut claim_author: HashMap<Hash, AuthorKey> = HashMap::new();
        let mut topic_claims: HashSet<Hash> = HashSet::new();
        for entry in entries.values() {
            if let Entry::Set {
                id,
                author,
                subject: on,
                name,
                ..
            } = entry
            {
                claim_author.insert(*id, *author);
                if *on == subject && name == "topic" {
                    topic_claims.insert(*id);
                }
            }
        }
        assert_eq!(topic_claims.len(), 40);
        let mut named: HashSet<Hash> = HashSet::new();
        let mut markers = 0usize;
        for entry in entries.values() {
            let Entry::Clear { id, claims, .. } = entry else {
                continue;
            };
            markers += 1;
            // One marker names claims of at most MAX_AFTER distinct authors:
            // the split respects the same cap as the frontier it rides on.
            let authors: HashSet<AuthorKey> =
                claims.iter().map(|claim| claim_author[claim]).collect();
            assert!(authors.len() <= MAX_AFTER, "a marker spans {authors:?}");
            // Each named claim sits in this marker's causal past.
            let seen = parents
                .get(id)
                .map(|named_parents| id_store::tag_claims::causal_past(named_parents, &parents))
                .unwrap_or_default();
            for claim in claims {
                assert!(named.insert(*claim), "a claim is named by two markers");
                assert!(
                    seen.contains(claim),
                    "a named claim is outside its marker's causal past"
                );
            }
        }
        // The clear split, and together the markers name exactly the 40
        // "topic" claims on the subject -- nothing else.
        assert!(markers > 1, "the clear did not split: {markers} marker(s)");
        assert_eq!(named, topic_claims);
        // The default view (#2090): this poster's markers hide nothing, so
        // every claim on the subject is still listed.
        assert_eq!(events.tags_on(subject).unwrap().len(), 41);
        assert_eq!(events.tags_on(other_subject).unwrap().len(), 1);
    }

    #[test]
    fn test_notes_revise_concurrently_and_merge_explicitly() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut events = LocalEvents::open(dir.path(), key(7)).unwrap();
        let note = events.create_note("text/markdown", b"first").unwrap();
        let a = events
            .revise_note(note, "text/markdown", b"branch a", &[note])
            .unwrap();
        let b = events
            .revise_note(note, "text/markdown", b"branch b", &[note])
            .unwrap();
        let record = events.note_history(note).unwrap();
        assert_eq!(record.id, note);
        assert_eq!(record.heads, {
            let mut heads = vec![a, b];
            heads.sort_by_key(|id| *id.as_bytes());
            heads
        });
        let merged = events
            .revise_note(note, "text/markdown", b"merged", &[a, b])
            .unwrap();
        let record = events.note_history(note).unwrap();
        assert_eq!(record.heads, vec![merged]);
        assert_eq!(record.revisions.len(), 4);
        // A parent that is not a revision of this note is refused before signing.
        assert!(
            events
                .revise_note(note, "text/markdown", b"bad", &[id(222)])
                .is_err()
        );
    }

    #[test]
    fn test_invalid_remote_revision_does_not_disable_valid_notes() {
        // PR #3908 Codex P1: a signed note.revise naming an unknown note
        // is applied by ingest (shape is all it checks); it must not make
        // notes(), note_history(), or revise_note() fail for valid notes.
        let dir = tempfile::TempDir::new().unwrap();
        let mut events = LocalEvents::open(dir.path(), key(7)).unwrap();
        let note = events.create_note("text/markdown", b"first").unwrap();
        let foreign = sign(
            &key(9),
            0,
            None,
            None,
            ChainExt {
                kind: NOTE_REVISE_KIND.to_owned(),
                group: None,
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: Some(NoteOp::Revise {
                    note: id(222),
                    content: DocumentRef::for_bytes("text/markdown", b"bogus").unwrap(),
                    parents: vec![id(223)],
                    proposal: None,
                }),
                link: None,
                checkpoint: None,
                rotation: None,

                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        let ingested = events.store.ingest(&foreign.bytes, None, now_ms()).unwrap();
        assert!(matches!(ingested, Ingest::Accepted { .. }), "{ingested:?}");
        let notes = events.notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].id, note);
        assert!(events.note_history(note).is_ok());
        assert!(
            events
                .revise_note(note, "text/markdown", b"second", &[note])
                .is_ok()
        );
    }

    #[test]
    fn test_cyclic_remote_revisions_do_not_disable_healthy_notes() {
        fn applied_create(byte: u8) -> AppliedNote {
            AppliedNote {
                id: id(byte),
                author: [1; 32],
                op: NoteOp::Create {
                    content: DocumentRef::for_bytes("text/markdown", b"note").unwrap(),
                },
            }
        }

        fn applied_revise(event: u8, note: u8, parents: &[u8]) -> AppliedNote {
            AppliedNote {
                id: id(event),
                author: [1; 32],
                op: NoteOp::Revise {
                    note: id(note),
                    content: DocumentRef::for_bytes("text/markdown", b"revision").unwrap(),
                    parents: parents.iter().map(|parent| id(*parent)).collect(),
                    proposal: None,
                },
            }
        }

        for cyclic in [
            vec![applied_revise(21, 20, &[21])],
            vec![applied_revise(21, 20, &[22]), applied_revise(22, 20, &[21])],
            vec![
                applied_revise(21, 20, &[22]),
                applied_revise(22, 20, &[23]),
                applied_revise(23, 20, &[21]),
            ],
        ] {
            let mut events = vec![
                applied_create(10),
                applied_revise(11, 10, &[10]),
                applied_create(20),
            ];
            events.extend(cyclic);
            events.push(applied_revise(24, 20, &[21]));

            let notes = fold_remote_notes(events).unwrap();
            assert_eq!(notes.len(), 2);
            assert_eq!(notes[0].id, id(10));
            assert_eq!(notes[0].revisions.len(), 2);
            assert_eq!(notes[1].id, id(20));
            assert_eq!(notes[1].revisions.len(), 1);
        }
    }

    #[test]
    fn test_remote_policy_events_fold_and_a_forged_one_is_quarantined() {
        // #16717: a note.set_access event received from a peer folds into the
        // note's recorded policy through the store projection, and a forged
        // one (signed by a non-Admin) is quarantined instead of disabling
        // the healthy notes around it.
        use id_store::notes::{NoteAccess, NoteGrant, NotePrincipal, NoteRole};

        fn applied_create(byte: u8) -> AppliedNote {
            AppliedNote {
                id: id(byte),
                author: [1; 32],
                op: NoteOp::Create {
                    content: DocumentRef::for_bytes("text/markdown", b"note").unwrap(),
                },
            }
        }

        fn applied_set_access(event: u8, note: u8, by: u8, parents: &[u8]) -> AppliedNote {
            AppliedNote {
                id: id(event),
                author: [by; 32],
                op: NoteOp::SetAccess {
                    note: id(note),
                    access: NoteAccess::Scoped(vec![NoteGrant {
                        principal: NotePrincipal::User([2; 32]),
                        role: NoteRole::Read,
                    }]),
                    parents: parents.iter().map(|parent| id(*parent)).collect(),
                },
            }
        }

        // The owner's policy event folds: the note record carries the policy.
        let notes = fold_remote_notes(vec![
            applied_create(10),
            applied_set_access(20, 10, 1, &[]),
            applied_create(30),
        ])
        .unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(
            notes[0].policy,
            Some(NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User([2; 32]),
                role: NoteRole::Read,
            }]))
        );
        assert_eq!(notes[0].policy_heads, vec![id(20)]);
        assert_eq!(notes[1].policy, None);

        // A forged policy event (author 9 holds no Admin) is quarantined:
        // both notes still fold, and the scoped note keeps no policy from
        // the forgery.
        let notes = fold_remote_notes(vec![
            applied_create(10),
            applied_set_access(20, 10, 9, &[]),
            applied_create(30),
        ])
        .unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].policy, None);
    }

    #[test]
    fn test_revise_reserves_parent_author_head_past_the_after_cap() {
        // PR #3908 Codex P2: with more other authors than MAX_AFTER, the
        // parent author's head must still be named in the revision's
        // `after`, or a receiver could apply the revision before its
        // parents arrive.
        let dir = tempfile::TempDir::new().unwrap();
        let subject = id(210);
        for byte in 1..=40u8 {
            foreign_claim(dir.path(), byte, subject, "topic");
        }
        let mut parent_events = LocalEvents::open(dir.path(), key(99)).unwrap();
        let note = parent_events
            .create_note("text/markdown", b"first")
            .unwrap();
        drop(parent_events);
        let mut events = LocalEvents::open(dir.path(), key(0)).unwrap();
        let revision = events
            .revise_note(note, "text/markdown", b"second", &[note])
            .unwrap();
        let author = events.author();
        let applied = events
            .read_store(|store| store.applied_events(&author, None, None, usize::MAX))
            .unwrap();
        let event = applied.iter().find(|e| e.id == revision).unwrap();
        assert!(event.header.extensions.after.contains(&note));
    }

    #[test]
    fn test_causal_order_puts_every_event_after_its_parents() {
        // 1 and 2 are roots. 3 names 1, and 4 names 3 and 2. 5 names nothing it did not see.
        let parents = HashMap::from([
            (id(1), Vec::new()),
            (id(2), Vec::new()),
            (id(3), vec![id(1)]),
            (id(4), vec![id(3), id(2)]),
            (id(5), Vec::new()),
        ]);
        let order = causal_order(&parents);
        assert_eq!(order.len(), 5);
        let position = |event: Hash| order.iter().position(|&found| found == event).unwrap();
        assert!(position(id(1)) < position(id(3)));
        assert!(position(id(3)) < position(id(4)));
        assert!(position(id(2)) < position(id(4)));
        // The same events in another map give the same order.
        assert_eq!(causal_order(&parents), order);
    }

    #[test]
    fn test_a_tag_that_the_store_would_refuse_is_refused_before_publish() {
        assert!(check_tag("topic", Some("plans")).is_ok());
        assert!(check_tag("", None).is_err());
        assert!(check_tag("e\u{301}", None).is_err());
    }

    #[test]
    fn test_publish_refuses_a_repeated_tag_pair_before_recording() {
        // Regression for #4772: a repeated exact (name, value) pair in one
        // publish call recorded two identical live claims. The batch must be
        // refused before anything is recorded, like the sibling validators
        // (tag.clear claim lists, ChainExt.after, note.revise parents).
        let (_dir, mut events) = open_events();
        assert_eq!(events.frontier().unwrap(), [] as [Head; 0]);
        for tags in [
            vec![
                ("city".to_owned(), Some("Seattle".to_owned())),
                ("city".to_owned(), Some("Seattle".to_owned())),
            ],
            vec![("city".to_owned(), None), ("city".to_owned(), None)],
        ] {
            assert!(events.publish("text/plain", b"hello", &tags).is_err());
            assert!(
                events.frontier().unwrap().is_empty(),
                "a refused publish records nothing"
            );
        }
    }

    #[test]
    fn test_publish_accepts_distinct_pairs_sharing_a_name() {
        // Same name with different values, and bare plus valued, are distinct
        // claims and must stay legal — only the exact pair repeats refuse.
        let (_dir, mut events) = open_events();
        let tags = vec![
            ("city".to_owned(), Some("Seattle".to_owned())),
            ("city".to_owned(), Some("Portland".to_owned())),
            ("city".to_owned(), None),
        ];
        let published = events.publish("text/plain", b"hello", &tags).unwrap();
        assert_eq!(published.claims.len(), 3);
        assert_eq!(events.tags_on(published.id).unwrap().len(), 3);
    }

    #[test]
    fn test_local_claim_is_reviewable_but_never_enters_the_shared_store() {
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        let before = events.read_store(|store| store.sync_entries()).unwrap();

        let id = events
            .set_tag_scoped(subject, "city", Some("Oslo"), TagScope::Local)
            .unwrap();

        let visible = events.tags_on(subject).unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, id);
        assert_eq!(visible[0].scope, TagScope::Local);
        assert_eq!(
            events.read_store(|store| store.tag_claims()).unwrap(),
            [] as [Claim; 0]
        );
        assert_eq!(
            events.read_store(|store| store.sync_entries()).unwrap(),
            before
        );
        assert_eq!(events.review_tags().unwrap(), visible);
        assert_eq!(
            events.search("city", Some("Oslo")).unwrap()[0].claims,
            visible
        );
    }

    #[test]
    fn test_local_claim_never_reaches_a_peer_but_shared_claim_does() {
        // Oracle: the peer node's own claim view (its `tags_on` after sync) —
        // the acceptance #4974 names. Sync here moves exactly what a range-sync
        // session moves: the bytes of every event in the sender's sync set,
        // decided by the peer store's own ingest. A local claim is never
        // signed and never enters the sync set, so there is nothing to leak;
        // this test proves that at the level the issue states, not only at
        // the store boundary.
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        events
            .set_tag_scoped(subject, "city", Some("Oslo"), TagScope::Local)
            .unwrap();
        events
            .set_tag_scoped(subject, "country", Some("Norway"), TagScope::Shared)
            .unwrap();

        let (_peer_dir, mut peer) = {
            let dir = tempfile::tempdir().unwrap();
            let events = LocalEvents::open(dir.path(), SigningKey::from_bytes(&[8; 32])).unwrap();
            (dir, events)
        };
        // Two passes: an event whose predecessor has not landed yet waits,
        // and the second pass delivers it, as a later sync session would.
        for _ in 0..2 {
            for (_key, id) in events.read_store(|store| store.sync_entries()).unwrap() {
                let bytes = events
                    .read_store(|store| store.sync_bytes(&id))
                    .unwrap()
                    .expect("a sync entry's bytes are stored");
                peer.store.ingest(&bytes, None, 0).unwrap();
            }
        }

        let peer_claims = peer.tags_on(subject).unwrap();
        assert!(
            peer_claims.iter().all(|claim| claim.name != "city"),
            "a local claim reached the peer: {peer_claims:?}"
        );
        let shared: Vec<_> = peer_claims
            .iter()
            .filter(|claim| claim.name == "country")
            .collect();
        assert_eq!(shared.len(), 1, "the shared claim must reach the peer");
        assert_eq!(shared[0].scope, TagScope::Shared);
        assert_eq!(shared[0].value.as_deref(), Some("Norway"));
    }

    #[test]
    fn test_scope_edit_moves_a_local_claim_to_shared_and_back() {
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        let local_id = events
            .set_tag_scoped(subject, "city", Some("Oslo"), TagScope::Local)
            .unwrap();

        assert_eq!(
            events
                .set_tag_scope(subject, "city", TagScope::Shared)
                .unwrap(),
            1
        );
        let shared = events.tags_on(subject).unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].scope, TagScope::Shared);
        assert_ne!(shared[0].id, local_id);
        assert_eq!(events.local.claims(), [] as [LocalClaim; 0]);
        assert_eq!(
            events.read_store(|store| store.tag_claims()).unwrap(),
            shared
        );

        assert_eq!(
            events
                .set_tag_scope(subject, "city", TagScope::Local)
                .unwrap(),
            1
        );
        let local = events.tags_on(subject).unwrap();
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].scope, TagScope::Local);
        assert_eq!(
            events.read_store(|store| store.tag_claims()).unwrap(),
            [] as [Claim; 0]
        );
    }

    #[test]
    fn test_scope_edit_to_shared_publishes_only_own_local_claims() {
        // Two identities can share one event store with different data
        // directories; the local store merged into this view can therefore
        // hold another author's local-only claims. Moving a tag to shared
        // must publish only this node's own claims and leave the foreign
        // local claim unpublished and intact (Codex review, PR #7344).
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        events
            .set_tag_scoped(subject, "city", Some("Oslo"), TagScope::Local)
            .unwrap();
        let foreign: AuthorKey = [9; 32];
        events
            .local
            .set(&foreign, subject, "city", Some("Bergen"))
            .unwrap();

        assert_eq!(
            events
                .set_tag_scope(subject, "city", TagScope::Shared)
                .unwrap(),
            1
        );

        let shared = events.read_store(|store| store.tag_claims()).unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].value.as_deref(), Some("Oslo"));
        let remaining = events.local.claims();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].author, foreign);
        assert_eq!(remaining[0].value.as_deref(), Some("Bergen"));
    }

    #[test]
    fn test_clear_tag_removes_local_claims_without_signing_a_clear() {
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        let before = events.read_store(|store| store.sync_entries()).unwrap();
        events
            .set_tag_scoped(subject, "city", Some("Oslo"), TagScope::Local)
            .unwrap();

        let (count, _) = events.clear_tag(subject, "city").unwrap();

        assert_eq!(count, 1);
        assert_eq!(events.tags_on(subject).unwrap(), [] as [Claim; 0]);
        assert_eq!(
            events.read_store(|store| store.sync_entries()).unwrap(),
            before
        );
    }

    fn open_events() -> (tempfile::TempDir, LocalEvents) {
        let dir = tempfile::tempdir().unwrap();
        let events = LocalEvents::open(dir.path(), SigningKey::from_bytes(&[7; 32])).unwrap();
        (dir, events)
    }

    #[test]
    fn test_shared_store_handle_reads_and_feeds_the_same_store() {
        // #5534: the store behind `LocalEvents` is the node's one
        // store, held through the shared handle. A clone of the handle
        // sees this node's writes, and events ingested through the
        // handle are visible to this node's own reads — the property
        // `id serve` needs to build the relay gate's graph frontier
        // over the store `LocalEvents` writes.
        let dir = tempfile::TempDir::new().unwrap();
        let mut events = LocalEvents::open(dir.path(), key(7)).unwrap();
        let shared = events.shared_store();

        // Out: the identity event `LocalEvents` publishes is the head
        // of the author's chain as the handle reads it.
        let identity = events
            .ensure_identity_event()
            .unwrap()
            .expect("the first identity event is published");
        let chain = shared
            .read(|store| Ok(store.chain(&events.author())?))
            .unwrap()
            .expect("the author's chain is in the shared store");
        assert_eq!(chain.head, Some(identity));

        // In: a foreign identity event ingested through the handle
        // appears in this node's frontier.
        let foreign = sign(
            &key(9),
            0,
            None,
            None,
            ChainExt {
                kind: IDENTITY_KIND.to_owned(),
                group: None,
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        let ingested = shared.ingest(&foreign.bytes, None, now_ms()).unwrap();
        assert!(matches!(ingested, Ingest::Accepted { .. }), "{ingested:?}");
        let frontier = events.frontier().unwrap();
        assert!(
            frontier
                .iter()
                .any(|head| head.author == *key(9).verifying_key().as_bytes()
                    && head.event == foreign.id),
            "the foreign event is missing from the frontier: {frontier:?}"
        );
    }

    fn publish_subject(events: &mut LocalEvents) -> Hash {
        events.publish("text/plain", b"hello", &[]).unwrap().id
    }

    fn set_claims(events: &mut LocalEvents, subject: Hash, name: &str, count: usize) {
        for i in 0..count {
            events.set_tag(subject, name, Some(&i.to_string())).unwrap();
        }
    }

    fn clear_chunks(events: &LocalEvents, subject: Hash) -> Vec<(Hash, usize)> {
        events
            .events_on(subject)
            .unwrap()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Clear { id, claims, .. } => Some((id, claims.len())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn test_clear_tag_chunks_a_clear_over_the_claim_cap() {
        // Regression for #1720: a name with more live claims than one tag.clear
        // may name (MAX_CLEAR_CLAIMS) could never be cleared at all.
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        let other_subject = publish_subject(&mut events);
        set_claims(&mut events, subject, "topic", MAX_CLEAR_CLAIMS + 1);
        events.set_tag(subject, "keep", None).unwrap();
        events.set_tag(other_subject, "topic", None).unwrap();

        let (count, event) = events.clear_tag(subject, "topic").unwrap();

        assert_eq!(count, MAX_CLEAR_CLAIMS + 1);
        let chunks = clear_chunks(&events, subject);
        assert_eq!(
            chunks.iter().map(|(_, size)| *size).collect::<Vec<_>>(),
            vec![MAX_CLEAR_CLAIMS, 1]
        );
        // The returned ID is the final chunk's, the one that completes the clear.
        assert_eq!(chunks.last().unwrap().0, event);
        assert!(
            events
                .tags_on(subject)
                .unwrap()
                .iter()
                .all(|claim| claim.name != "topic")
        );
        // Other names, and the same name on other subjects, are untouched.
        assert_eq!(events.tags_on(subject).unwrap().len(), 1);
        assert_eq!(events.tags_on(other_subject).unwrap().len(), 1);
    }

    #[test]
    fn test_clear_tag_chunks_600_claims_into_three_events() {
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        set_claims(&mut events, subject, "topic", 600);

        let (count, event) = events.clear_tag(subject, "topic").unwrap();

        assert_eq!(count, 600);
        let chunks = clear_chunks(&events, subject);
        assert_eq!(
            chunks.iter().map(|(_, size)| *size).collect::<Vec<_>>(),
            vec![
                MAX_CLEAR_CLAIMS,
                MAX_CLEAR_CLAIMS,
                600 - 2 * MAX_CLEAR_CLAIMS
            ]
        );
        assert_eq!(chunks.last().unwrap().0, event);
        assert_eq!(events.tags_on(subject).unwrap(), [] as [Claim; 0]);
    }

    #[test]
    fn test_clear_tag_at_or_under_the_cap_records_one_event() {
        let (_dir, mut events) = open_events();
        let subject = publish_subject(&mut events);
        set_claims(&mut events, subject, "topic", 3);

        let (count, event) = events.clear_tag(subject, "topic").unwrap();

        assert_eq!(count, 3);
        assert_eq!(clear_chunks(&events, subject), vec![(event, 3)]);
        // Nothing left to clear is still an error.
        assert!(events.clear_tag(subject, "topic").is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod chat_tests {
    use super::*;
    use id_core::membership::AuthId;
    use id_core::membership::body::encode_body;
    use p2panda_auth::group::{GroupAction, GroupMember};

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    fn individual(key: &SigningKey) -> GroupMember<AuthId> {
        GroupMember::Individual(AuthId::Key(*key.verifying_key().as_bytes()))
    }

    /// The channel create event (Alice creates, Bob is a member) and its encoded body.
    fn create_event(alice: &SigningKey, bob: &SigningKey) -> (Event, Vec<u8>) {
        let action = GroupAction::Create {
            initial_members: vec![
                (individual(alice), p2panda_auth::Access::manage()),
                (individual(bob), p2panda_auth::Access::write()),
            ],
        };
        let body = encode_body(&action).unwrap();
        let ext = ChainExt {
            kind: "group.op".to_owned(),
            group: None,
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            chat: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            anchor: None,
            thread: None,
        };
        let event = sign(alice, 0, None, Some(&body), ext).unwrap();
        (event, body)
    }

    /// A node whose store already holds the channel create, as sync would have brought it.
    fn node(dir: &Path, key: SigningKey, create: &Event, body: &[u8]) -> LocalEvents {
        let mut node = LocalEvents::open(dir, key).unwrap();
        node.store.ingest(&create.bytes, Some(body), 0).unwrap();
        node
    }

    /// Moves `from`'s applied chat-family events into `to`'s store, as a sync session
    /// would.
    fn exchange(from: &LocalEvents, to: &mut LocalEvents) {
        let events = from
            .read_store(|store| store.applied_events(&from.author(), None, None, usize::MAX))
            .unwrap();
        for event in &events {
            if matches!(
                event.header.extensions.kind.as_str(),
                CHAT_MESSAGE_KIND | CHAT_ANCHOR_KIND
            ) {
                to.store.ingest(&event.bytes, None, now_ms()).unwrap();
            }
        }
    }

    /// How many applied `chat.anchor.v1` events `node` holds.
    fn anchor_events(node: &LocalEvents) -> usize {
        node.read_store(|store| store.applied_events(&node.author(), None, None, usize::MAX))
            .unwrap()
            .iter()
            .filter(|event| event.header.extensions.kind == CHAT_ANCHOR_KIND)
            .count()
    }

    /// An `about` anchor of `conversation` to `object` by its `author`.
    fn about_anchor(object: Hash, author: AuthorKey) -> ChatAnchor {
        use id_store::chat_anchor::{AnchorRelation, ObjectRef};
        ChatAnchor::bind(ObjectRef::new(object, author), AnchorRelation::About, None).unwrap()
    }

    impl LocalEvents {
        /// Two members with independent stores and the same signed group.
        pub(crate) fn discussion_pair(a: &Path, b: &Path) -> (Self, Self, Hash) {
            let (alice, bob) = (key(71), key(72));
            let (create, body) = create_event(&alice, &bob);
            (
                node(a, alice, &create, &body),
                node(b, bob, &create, &body),
                create.id,
            )
        }
    }

    // Oracle: two replicas of the signed log produce the same graph. Unknown,
    // wrong-target and cross-group references never become local posts.
    #[test]
    fn test_discussion_exchange_and_audience() {
        let (alice, bob) = (key(61), key(62));
        let (create, body) = create_event(&alice, &bob);
        let group = create.id;
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let c = tempfile::tempdir().unwrap();
        let mut first = node(a.path(), alice, &create, &body);
        let mut second = node(b.path(), bob, &create, &body);
        let mut outsider = node(c.path(), key(63), &create, &body);
        let image = Hash::digest(b"image");
        let mut draft = DiscussionDraft {
            target: "https://EXAMPLE.org:443/note#p1".into(),
            text: "  From the editor  ".into(),
            category: Some("design".into()),
            image: Some(format!("content/raw-blake3-256.{}", image.to_hex())),
            reply_to: None,
            quote: None,
        };
        assert!(matches!(
            outsider.discussions(group),
            Err(DiscussionError::Forbidden)
        ));
        assert!(matches!(
            outsider.send_discussion(group, draft.clone()),
            Err(DiscussionError::Forbidden)
        ));
        let source = first.send_discussion(group, draft.clone()).unwrap();
        assert_eq!(source.draft.text, "From the editor");
        assert_eq!(source.draft.target, "https://example.org/note#p1");
        assert_eq!(
            first.chat_timeline(group).unwrap()[0].message.links[0].hash,
            image
        );
        draft.image = None;
        draft.text = "A reply".into();
        draft.reply_to = Some(source.id);
        assert!(matches!(
            second.send_discussion(group, draft.clone()),
            Err(DiscussionError::Reference)
        ));
        exchange(&first, &mut second);
        let reply = second.send_discussion(group, draft.clone()).unwrap();
        draft.target = "id:app/forum".into();
        assert!(matches!(
            second.send_discussion(group, draft.clone()),
            Err(DiscussionError::Reference)
        ));
        draft.reply_to = None;
        draft.quote = Some(reply.id);
        draft.text = "Cross-app quote".into();
        let quote = second.send_discussion(group, draft.clone()).unwrap();
        // Simulate a peer that sends a valid signed chat payload without
        // its required typed quote link. It must not enter the projection.
        let row = second.chat_timeline(group).unwrap().pop().unwrap();
        assert_eq!(row.message.links[0].hash, reply.id);
        assert_eq!(row.message.links[0].author, second.author());
        second
            .send_chat(group, ChatMessage::new(&row.message.text, vec![]).unwrap())
            .unwrap();
        exchange(&second, &mut first);
        assert_eq!(first.discussions(group).unwrap(), [source, reply, quote]);
        assert_eq!(
            first.discussions(group).unwrap(),
            second.discussions(group).unwrap()
        );
        let (other, bytes) = create_event(&key(64), &key(62));
        second.store.ingest(&other.bytes, Some(&bytes), 0).unwrap();
        assert!(matches!(
            second.send_discussion(other.id, draft),
            Err(DiscussionError::Reference)
        ));
        assert!(second.discussions(other.id).unwrap().is_empty());
    }

    #[test]
    fn test_two_members_exchange_chat_and_a_non_member_is_refused() {
        let (alice, bob, carol) = (key(51), key(52), key(53));
        let (create, body) = create_event(&alice, &bob);
        let group = create.id;
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let dir_c = tempfile::tempdir().unwrap();
        let mut node_a = node(dir_a.path(), alice, &create, &body);
        let mut node_b = node(dir_b.path(), bob, &create, &body);
        let mut node_c = node(dir_c.path(), carol, &create, &body);

        // A non-member's write is refused at admission: nothing is signed or recorded.
        let refused = node_c.send_chat(group, ChatMessage::new("carol here", Vec::new()).unwrap());
        assert!(refused.is_err());
        assert_eq!(
            node_c
                .read_store(|store| store.chat_records(&group))
                .unwrap(),
            [] as [id_store::chat::ChatRecord; 0]
        );

        let first = node_a
            .send_chat(
                group,
                ChatMessage::new("hello from alice", Vec::new()).unwrap(),
            )
            .unwrap();
        let second = node_b
            .send_chat(
                group,
                ChatMessage::new("hello from bob", Vec::new()).unwrap(),
            )
            .unwrap();

        exchange(&node_a, &mut node_b);
        exchange(&node_b, &mut node_a);

        let timeline_a = node_a.chat_timeline(group).unwrap();
        let timeline_b = node_b.chat_timeline(group).unwrap();
        let texts_a: Vec<&str> = timeline_a
            .iter()
            .map(|record| record.message.text.as_str())
            .collect();
        let texts_b: Vec<&str> = timeline_b
            .iter()
            .map(|record| record.message.text.as_str())
            .collect();
        assert_eq!(texts_a, texts_b);
        assert_eq!(texts_a.len(), 2);
        let ids: Vec<Hash> = timeline_a.iter().map(|record| record.id).collect();
        assert!(ids.contains(&first));
        assert!(ids.contains(&second));
    }

    #[test]
    fn test_two_members_exchange_anchors_and_a_non_member_is_refused() {
        use id_store::chat_anchor::LinkState;

        let (alice, bob, carol) = (key(61), key(62), key(63));
        let (alice_key, bob_key) = (
            *alice.verifying_key().as_bytes(),
            *bob.verifying_key().as_bytes(),
        );
        let (create, body) = create_event(&alice, &bob);
        let group = create.id;
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let dir_c = tempfile::tempdir().unwrap();
        let mut node_a = node(dir_a.path(), alice, &create, &body);
        let mut node_b = node(dir_b.path(), bob, &create, &body);
        let mut node_c = node(dir_c.path(), carol, &create, &body);

        // A non-member's anchor is refused at admission: nothing is signed or recorded,
        // and the non-member's read stays closed.
        let refused = node_c.send_anchor(
            group,
            about_anchor(Hash::digest(b"first object"), alice_key),
        );
        assert!(refused.is_err());
        assert_eq!(anchor_events(&node_c), 0);
        assert!(node_c.anchor_projection(group).is_err());

        // Two members bind this conversation to two objects.
        let first = node_a
            .send_anchor(
                group,
                about_anchor(Hash::digest(b"first object"), alice_key),
            )
            .unwrap();
        let second = node_b
            .send_anchor(group, about_anchor(Hash::digest(b"second object"), bob_key))
            .unwrap();

        exchange(&node_a, &mut node_b);
        exchange(&node_b, &mut node_a);

        let projection_a = node_a.anchor_projection(group).unwrap();
        let projection_b = node_b.anchor_projection(group).unwrap();
        assert_eq!(projection_a, projection_b);

        let link_ids: Vec<Hash> = projection_a.links.iter().map(|link| link.link_id).collect();
        assert!(link_ids.contains(&first));
        assert!(link_ids.contains(&second));
        assert_eq!(link_ids.len(), 2);
        assert!(
            projection_a
                .links
                .iter()
                .all(|link| { link.state == LinkState::Current && link.conversation == group })
        );
    }

    /// Moves every applied event of `from`'s author, with its body, into `to`'s store,
    /// as a sync session would: notes and thread events alike.
    fn exchange_all(from: &LocalEvents, to: &LocalEvents) {
        let carried = from
            .read_store(|store| {
                let mut carried = Vec::new();
                for event in store.applied_events(&from.author(), None, None, usize::MAX)? {
                    let body = store.stored_body(&event.id)?;
                    carried.push((event, body));
                }
                Ok(carried)
            })
            .unwrap();
        for (event, body) in carried {
            to.store
                .ingest(&event.bytes, body.as_deref(), now_ms())
                .unwrap();
        }
    }

    #[test]
    fn test_a_proposal_is_accepted_by_the_note_revision_that_cites_it() {
        use id_store::chat::{ChatLink, ChatLinkKind};
        use id_store::chat_anchor::ObjectRef;
        use id_store::thread_resolution::{
            BaseStanding, ChatProposal, ChatProposalRejection, ChatResolution, ProposalState,
            ThreadEvent,
        };

        let (alice, bob, carol) = (key(71), key(72), key(73));
        let (alice_key, bob_key) = (
            *alice.verifying_key().as_bytes(),
            *bob.verifying_key().as_bytes(),
        );
        let (create, body) = create_event(&alice, &bob);
        let group = create.id;
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let dir_c = tempfile::tempdir().unwrap();
        let mut node_a = node(dir_a.path(), alice, &create, &body);
        let mut node_b = node(dir_b.path(), bob, &create, &body);
        let mut node_c = node(dir_c.path(), carol, &create, &body);

        // Alice's note is the object; the thread is any root in the conversation.
        let note = node_a.create_note("text/markdown", b"first").unwrap();
        let object = ObjectRef::new(note, alice_key);
        let thread = Hash::digest(b"the thread root");
        let blob = |seed: &[u8]| ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(seed),
            author: bob_key,
            hint: None,
        };
        let propose = |seed: &[u8]| {
            ThreadEvent::Proposal(ChatProposal {
                object,
                base: note,
                content: blob(seed),
                thread,
                supersedes: None,
            })
        };

        // A non-member's proposal is refused at admission, and its read stays closed.
        assert!(node_c.send_thread_event(group, propose(b"carol")).is_err());
        assert!(node_c.thread_projection(group).is_err());

        // Bob proposes twice, then rejects his own second proposal: he has not
        // written the note, so the rejection does not count.
        let accepted = node_b.send_thread_event(group, propose(b"take")).unwrap();
        let open = node_b.send_thread_event(group, propose(b"leave")).unwrap();
        let rejection = node_b
            .send_thread_event(
                group,
                ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: open,
                    reason: blob(b"why"),
                }),
            )
            .unwrap();
        exchange_all(&node_a, &node_b);
        exchange_all(&node_b, &node_a);

        // Alice accepts the first by making the edit that cites it, then resolves
        // the thread with that edit.
        assert!(
            node_c
                .accept_thread_proposal(group, accepted, "text/markdown", b"taken", &[])
                .is_err()
        );
        let unknown = Hash::digest(b"no such proposal");
        assert!(
            node_a
                .accept_thread_proposal(group, unknown, "text/markdown", b"taken", &[])
                .is_err()
        );
        let outcome = node_a
            .accept_thread_proposal(group, accepted, "text/markdown", b"taken", &[])
            .unwrap();
        assert_eq!(outcome.note, note);
        assert_eq!(outcome.line, format!("accept {}", accepted.to_hex()));
        // The proposal's content is the blob of `take`, so `taken` is an edit of it.
        assert!(!outcome.matches_proposal);
        let edit = outcome.revision;
        let resolution = node_a
            .send_thread_event(
                group,
                ThreadEvent::Resolution(ChatResolution::edit(thread, object, edit)),
            )
            .unwrap();
        exchange_all(&node_a, &node_b);

        let projection_a = node_a.thread_projection(group).unwrap();
        let projection_b = node_b.thread_projection(group).unwrap();
        assert_eq!(projection_a, projection_b);
        let state = |id: Hash| {
            projection_a
                .proposals
                .iter()
                .find(|record| record.id == id)
                .unwrap()
                .clone()
        };
        assert_eq!(state(accepted).state, ProposalState::Accepted);
        assert_eq!(state(accepted).accepted_by, vec![edit]);
        assert_eq!(state(open).state, ProposalState::Proposed);
        assert_eq!(projection_a.refused, vec![rejection]);
        let resolved = projection_a.resolution_of(&thread).unwrap();
        assert_eq!(resolved.heads.len(), 1);
        assert_eq!(resolved.heads[0].id, resolution);
        assert_eq!(projection_a.resolutions_producing(&object, &edit).len(), 1);

        // The open proposal was made against the note's create, which the edit
        // replaced as the head, so the editor shows it stale.
        let heads = node_a.note_history(note).unwrap().heads;
        let review = projection_a.review(&object, &heads);
        let open_review = review.iter().find(|r| r.record.id == open).unwrap();
        assert_eq!(open_review.base, BaseStanding::Stale { heads });
        let taken = review.iter().find(|r| r.record.id == accepted).unwrap();
        assert_eq!(taken.base, BaseStanding::Closed);

        // The text view: the resolution line first, then one line per proposal, with
        // the open one marked stale against the note's current head. A non-member's
        // read stays closed.
        let lines = node_a.thread_lines(group).unwrap();
        assert_eq!(
            lines.len(),
            1 + node_a.thread_view(group).unwrap().proposals.len()
        );
        assert!(lines[0].starts_with(&format!("thread {} resolved: edit ", thread.to_hex())));
        let open_line = lines
            .iter()
            .find(|line| line.starts_with(&format!("proposal {} ", open.to_hex())))
            .unwrap();
        assert!(open_line.contains("stale"), "{open_line}");
        assert!(lines.iter().all(|line| !line.starts_with("refused events")));
        assert!(node_c.thread_lines(group).is_err());
        assert!(node_a.is_member(group).unwrap());
        assert!(!node_c.is_member(group).unwrap());
    }

    #[test]
    fn test_a_thread_line_signs_the_step_it_names_and_only_for_a_member() {
        use id_store::thread_resolution::CHAT_RESOLUTION_KIND;

        let (alice, bob, carol) = (key(74), key(75), key(76));
        let (create, body) = create_event(&alice, &bob);
        let group = create.id;
        let dir_a = tempfile::tempdir().unwrap();
        let dir_c = tempfile::tempdir().unwrap();
        let mut node_a = node(dir_a.path(), alice, &create, &body);
        let mut node_c = node(dir_c.path(), carol, &create, &body);
        let thread = Hash::digest(b"a thread to close").to_hex();

        // The line is written back in its canonical form, and the step it names is
        // signed and shows in the member's thread view.
        let step = node_a
            .send_thread_line(group, &format!("  resolve {thread}   no-action "))
            .unwrap();
        assert_eq!(step.kind, CHAT_RESOLUTION_KIND);
        assert_eq!(step.line, format!("resolve {thread} no-action"));
        let lines = node_a.thread_lines(group).unwrap();
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(&format!("thread {thread} resolved: no action"))),
            "{lines:?}"
        );

        // `accept` names no event of its own, a malformed line is refused before
        // anything is signed, and a non-member's step is refused at admission.
        let accept = node_a.send_thread_line(group, &format!("accept {thread}"));
        assert!(
            accept
                .unwrap_err()
                .to_string()
                .contains("names no thread event")
        );
        assert!(node_a.send_thread_line(group, "resolve nonsense").is_err());
        assert!(
            node_c
                .send_thread_line(group, &format!("resolve {thread} no-action"))
                .is_err()
        );
        assert_eq!(node_a.thread_lines(group).unwrap(), lines);
    }

    #[test]
    fn test_send_rate_admits_the_configured_burst_and_refuses_past_it() {
        let (alice, bob) = (key(54), key(55));
        let (create, body) = create_event(&alice, &bob);
        let group = create.id;
        let dir = tempfile::tempdir().unwrap();
        let mut node = node(dir.path(), alice, &create, &body);
        // The configuration seam (#3950): a small burst in a wide window, so the test
        // does not depend on how fast the sends happen. The default configuration is
        // the world-chat 50 per 10 seconds, unit-tested in the chat module.
        node.chat_rate = SendRate::new(id_store::chat::ChatRateConfig {
            max: 3,
            window_ms: 60_000,
        });
        for index in 0..3 {
            node.send_chat(
                group,
                ChatMessage::new(&format!("message {index}"), Vec::new()).unwrap(),
            )
            .unwrap();
        }
        let refused = node.send_chat(group, ChatMessage::new("one too many", Vec::new()).unwrap());
        assert!(refused.is_err());
    }

    /// Oracle: the #2036 design record §4.6 and its acceptance
    /// criterion 8 — compaction reclaims only caller-declared
    /// live-class bytes below each author's retain frontier, keeps
    /// every durable fact and checkpoint, and the store stays valid
    /// (`EventStore::check_invariants`, the store's own oracle). The
    /// node's seam is [`LocalEvents::compact`]: the same store `id
    /// doc`, `id claim` and range sync write through, so what it
    /// publishes is the production caller #5534 asks for.
    #[test]
    fn test_compact_reclaims_live_chat_and_keeps_durable_facts() {
        let alice = key(60);
        let (create, body) = create_event(&alice, &key(61));
        let group = create.id;
        let dir = tempfile::tempdir().unwrap();
        let mut node = node(dir.path(), alice, &create, &body);
        let author = node.author();

        // Live-class history the policy will reclaim, plus durable
        // facts (a document, a chat anchor) that must survive it.
        let mut chat_ids = Vec::new();
        for index in 0..6 {
            chat_ids.push(
                node.send_chat(
                    group,
                    ChatMessage::new(&format!("message {index}"), Vec::new()).unwrap(),
                )
                .unwrap(),
            );
        }
        let document = node.publish("text/plain", b"durable", &[]).unwrap();
        let anchor = node
            .send_anchor(
                group,
                ChatAnchor::bind(
                    id_store::chat_anchor::ObjectRef::new(document.id, node.author()),
                    id_store::chat_anchor::AnchorRelation::About,
                    None,
                )
                .unwrap(),
            )
            .unwrap();

        // No caller-declared live kinds: nothing is eligible, and the
        // store is unchanged.
        let policy = crate::event_store::CompactionPolicy::default();
        assert_eq!(node.compact(&policy).unwrap(), 0);
        assert!(
            node.read_store(|store| store.event_by_id(&chat_ids[0]))
                .unwrap()
                .is_some(),
            "a chat event lost its bytes without a live-kinds declaration"
        );

        // The channel policy — chat declared live, three recent sends
        // always kept. Alice's chain holds eight events (six chat, a
        // document, an anchor), so the frontier is 8 - 3 = 5 and the
        // five chat events below it are reclaimed; the document and
        // the anchor are durable and stay.
        let policy = crate::event_store::CompactionPolicy {
            live_kinds: [CHAT_MESSAGE_KIND.to_owned()].into(),
            retain_recent: 3,
        };
        assert_eq!(node.compact(&policy).unwrap(), 5);
        // Compaction is idempotent at this seam too.
        assert_eq!(node.compact(&policy).unwrap(), 0);

        // Presence and application survive for every event: a
        // compacted event's residue keeps it present and applied,
        // and the roster still reads through the residue. (The
        // timeline projection needs message bodies, so it cannot
        // list compacted events; presence is the residue's promise.)
        assert!(
            node.read_store(|store| store.roster(&group))
                .unwrap()
                .contains(&author),
            "the roster no longer reads through the compaction residue"
        );
        for id in &chat_ids {
            assert!(
                node.read_store(|store| store.validity_now(id)).unwrap()
                    == crate::event_store::Validity::Applies,
                "chat {id} changed its verdict under compaction"
            );
        }
        // Durable facts keep their bytes.
        assert!(
            node.read_store(|store| store.event_by_id(&document.id))
                .unwrap()
                .is_some()
        );
        assert!(
            node.read_store(|store| store.event_by_id(&anchor))
                .unwrap()
                .is_some()
        );

        // The node still writes after compaction: the chain head and
        // the backlink resolution are intact.
        let after = node
            .send_chat(
                group,
                ChatMessage::new("still writing", Vec::new()).unwrap(),
            )
            .unwrap();
        assert_ne!(after, group);
        node.read_store(EventStore::check_invariants).unwrap();

        // The store reopens with the compaction residue intact (the
        // reopen half of criterion 8): a fresh node over the same
        // directory still resolves the roster and the post-compaction
        // write, and the surviving recent chat is still readable.
        drop(node);
        let reopened = LocalEvents::open(dir.path(), key(61)).unwrap();
        assert!(
            reopened
                .read_store(|store| store.roster(&group))
                .unwrap()
                .contains(&reopened.author()),
            "the reopened store lost the roster"
        );
        assert!(
            reopened
                .read_store(|store| store.event_by_id(&after))
                .unwrap()
                .is_some(),
            "the reopened store lost the post-compaction write"
        );
        assert!(
            !reopened.chat_timeline(group).unwrap().is_empty(),
            "the reopened store lost the surviving recent chat"
        );
        reopened.read_store(EventStore::check_invariants).unwrap();
    }
}
