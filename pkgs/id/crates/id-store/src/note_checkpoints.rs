//! Note checkpoints for collaborative editing (#3819, Phase 3 of the #2048
//! Zettelkasten design): the checkpoint core that ties a live editing
//! session to the durable note graph [`crate::notes`] defines.
//!
//! The split this module enforces is the phase's first rule: editor steps
//! stay ephemeral (they live in the session, never in the graph), and what
//! crosses into the graph is a *checkpoint* — one signed `note.revise`
//! event (a [`NoteOp::Revise`]) naming the note's stable ID, the verified
//! blob content the editor had reached, and the parent revision(s) it
//! builds on. A checkpoint is published only at an explicit point (save,
//! blur, session end — the session owner's call), never per keystroke.
//!
//! Concurrency is the graph's, unchanged: two sessions that checkpoint
//! from the same head produce two heads, and nothing here picks a winner.
//! [`NoteCheckpoints::checkpoint_on_heads`] refuses a multi-head note —
//! joining heads is a decision, and it is made only through the explicit
//! [`NoteCheckpoints::merge`]. A session working from a stale head names
//! that head as its parent and forks, exactly as an offline edit should.
//!
//! The log is reconstructible: [`NoteCheckpoints::from_events`] rebuilds
//! it from the applied note events alone (a restart, a sync from a peer),
//! and the fold is order-independent, so the rebuilt heads are the heads
//! the live log had. Policies travel with the events (#16717): every
//! policy change is a signed `note.set_access` event in the log, folded
//! under the authority and restrictive-merge rules of
//! [`crate::notes`], so a rebuilt log enforces the boundary the live log
//! had — a policy is never silently reopened by a rebuild. Policies a
//! host recorded before policy events existed, and has not yet restated
//! as one, still arrive through the snapshot: the host persists
//! [`NoteCheckpoints::policies`] alongside the events and re-states it
//! with [`NoteCheckpoints::seed_policies`], under the precedence rule
//! that folded policy events win over a disagreeing record. Persistence
//! and transport of the events are the event store's business, as for
//! every other kind; this core owns the checkpoint rules and nothing
//! else.

use std::collections::HashMap;
use std::sync::Arc;

use p2panda_core::Hash;
use serde::{Deserialize, Serialize};

use id_core::waiting::AuthorKey;

use crate::documents::DocumentRef;
use crate::notes::{
    AppliedNote, CREATE_KIND, NoteError, NoteFoldError, NoteOp, NoteRecord, REVISE_KIND,
    SET_ACCESS_KIND, check_note_op, fold_notes, mint_policy_event_id,
};

/// The note access vocabulary ([`NoteRole`], [`NotePrincipal`], [`NoteGrant`],
/// [`NoteAccess`]) is defined with the note operations in [`crate::notes`] — the
/// `note.set_access` operation carries it in the signed header — and re-exported
/// here at its historical path.
pub use crate::notes::{NoteAccess, NoteGrant, NotePrincipal, NoteRole};

/// Why a checkpoint operation was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointError {
    /// The operation breaks the note rules ([`check_note_op`]).
    #[error(transparent)]
    Note(#[from] NoteError),
    /// The resulting event set does not fold ([`fold_notes`]).
    #[error(transparent)]
    Fold(#[from] NoteFoldError),
    /// The named note has no create event in the log.
    #[error("note {0} has no create event in the checkpoint log")]
    UnknownNote(Hash),
    /// A follow-on checkpoint was asked to build on the current heads
    /// of a note that has more than one: joining heads is an explicit
    /// merge, never a side effect of saving.
    #[error("note {note} has heads {heads:?}; a merge must name them explicitly")]
    ExplicitMergeRequired {
        /// The note whose heads would have been joined silently.
        note: Hash,
        /// The current heads, in ID order.
        heads: Vec<Hash>,
    },
    /// The author holds no grant that lets them do this with the
    /// note (#2048 Q2: appends are by write grant, attributed; policy
    /// changes are by admin grant or the note's owner).
    #[error("author {author:?} holds no grant permitting this on note {note}")]
    NotAuthorized {
        /// The note the author was refused on.
        note: Hash,
        /// The key that signed (or tried to sign) the refused event.
        author: AuthorKey,
    },
    /// A merge was asked for on a note with fewer than two heads:
    /// there is nothing concurrent to join.
    #[error("note {note} has heads {heads:?}; a merge joins at least two")]
    NotConcurrent {
        /// The note the merge was asked for.
        note: Hash,
        /// The current heads, in ID order.
        heads: Vec<Hash>,
    },
}

/// One note's recorded access policy: the durable snapshot form of a policy.
/// Since #16717 the log's `note.set_access` events are a policy's primary
/// durable form; these records are the restore path for policies a host
/// recorded before policy events existed (or has not yet restated as one):
/// the host persists them alongside [`NoteCheckpoints::events`] and
/// re-states them with [`NoteCheckpoints::seed_policies`] after a rebuild.
/// Where a note's events fold to a policy, the folded policy wins and a
/// disagreeing record is refused. The owner is the note's create event's
/// author; a record naming anyone else is refused by `seed_policies`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotePolicyRecord {
    /// The note's stable ID: its `note.create` event's ID.
    pub note: Hash,
    /// The note's owner: its create event's author, who always holds Admin.
    pub owner: AuthorKey,
    /// The note's access policy.
    pub access: NoteAccess,
}

/// Resolves group membership roles for access checks: given a group
/// and a member key, the member's note role in that group, or
/// `None` when the member holds none. The host builds this over its
/// folded group state (in `id-web`, the groups projection); the
/// checkpoint core never folds groups itself. [`GroupRoles::none`]
/// is the resolver that knows no groups — user grants and public
/// notes still work in full.
#[derive(Clone)]
pub struct GroupRoles {
    inner: Arc<dyn Fn(Hash, AuthorKey) -> Option<NoteRole> + Send + Sync>,
}

impl GroupRoles {
    /// A resolver over a closure answering group roles.
    pub fn new(
        resolver: impl Fn(Hash, AuthorKey) -> Option<NoteRole> + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(resolver),
        }
    }

    /// The resolver that knows no groups.
    #[must_use]
    pub fn none() -> Self {
        Self::new(|_, _| None)
    }

    /// The member's note role in the group, if any.
    #[must_use]
    pub fn role(&self, group: Hash, member: AuthorKey) -> Option<NoteRole> {
        (self.inner)(group, member)
    }
}

impl std::fmt::Debug for GroupRoles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupRoles(..)")
    }
}

impl Default for GroupRoles {
    fn default() -> Self {
        Self::none()
    }
}

/// One note's *seeded* access state: who created it (the owner, who
/// always holds Admin and retains grant/revoke, #2048 Q2) and the
/// policy a host re-stated from its snapshot. This is the base layer
/// only: a note whose log holds `note.set_access` events takes its
/// policy from the fold, which wins over this layer (see
/// [`NoteCheckpoints::seed_policies`]). A note with neither a folded
/// policy nor a seeded record is owner-created and
/// [`NoteAccess::Public`] — and for a note whose policy was recorded
/// only in a snapshot that is never re-stated, that is still a policy
/// silently reopened to public, which is why hosts restate recorded
/// policies as policy events (the #16717 migration path).
#[derive(Clone, Debug, PartialEq, Eq)]
struct NotePolicy {
    owner: AuthorKey,
    access: NoteAccess,
}

/// The checkpoint log for collaborative notes: the applied note events
/// checkpoints are made of, folded on demand into per-note records and
/// heads. Events are appended only after the whole log still folds, so
/// a refused checkpoint leaves the log exactly as it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteCheckpoints {
    events: Vec<AppliedNote>,
    /// Per-note *seeded* access policies, keyed by note ID: the base
    /// layer re-stated by [`Self::seed_policies`] for notes whose
    /// policies are not (yet) carried as events. Policies set through
    /// [`Self::create_with_access`] or [`Self::set_access`] live in
    /// the event log itself and are read from the fold, never from
    /// this map. A note with no folded policy and no entry here is
    /// owner-created (by its create event's author) and
    /// [`NoteAccess::Public`]: the Q3 default — that is what
    /// [`Self::access`] reports. [`crate::read_authority`] instead
    /// falls such a note through to the user default, then the server
    /// default, before public, so "no policy set" stays observable.
    policies: HashMap<Hash, NotePolicy>,
}

impl NoteCheckpoints {
    /// An empty log: no notes, no checkpoints.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Rebuilds a log from applied note events — the restart/sync path:
    /// the events are the durable state, and the fold they produce is
    /// the state the live log had. Policies set as `note.set_access`
    /// events travel with the events and fold back with them (#16717);
    /// only policies a host recorded before policy events existed need
    /// re-stating with [`Self::seed_policies`] — use
    /// [`Self::from_events_with_policies`] when the host has both.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::Fold`] when the events do not fold
    /// (duplicate IDs, a revision naming an unknown note or parent, a
    /// cycle, a policy event its author held no Admin to sign).
    pub fn from_events(events: Vec<AppliedNote>) -> Result<Self, CheckpointError> {
        fold_notes(&events)?;
        Ok(Self {
            events,
            policies: HashMap::new(),
        })
    }

    /// [`Self::from_events`], with snapshot records for the policies
    /// the events do not carry: the rebuild restores the boundary
    /// exactly as the live log had it. Seed order matters — the events
    /// first (the notes must exist), then the policies.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::from_events`], and of
    /// [`Self::seed_policies`] for a record naming an unknown note, an
    /// owner other than the note's create author, or a policy that
    /// disagrees with the one the note's events fold to.
    pub fn from_events_with_policies(
        events: Vec<AppliedNote>,
        policies: Vec<NotePolicyRecord>,
    ) -> Result<Self, CheckpointError> {
        let mut rebuilt = Self::from_events(events)?;
        rebuilt.seed_policies(policies)?;
        Ok(rebuilt)
    }

    /// The applied note events, in the order they were recorded. This
    /// is the durable form of the log: persist or sync these and
    /// [`Self::from_events`] rebuilds the rest.
    #[must_use]
    pub fn events(&self) -> &[AppliedNote] {
        &self.events
    }

    /// The recorded access policy of every note that has one, in
    /// note ID order: the snapshot form of the policies, to persist
    /// alongside [`Self::events`] and re-state with
    /// [`Self::seed_policies`] after a rebuild. A policy folded from
    /// the note's `note.set_access` events is reported from the fold;
    /// a seeded policy from the seeded layer. Only recorded
    /// policies appear — a note with none is absent, not reported
    /// as [`NoteAccess::Public`]: reporting the effective policy
    /// here would re-state a Public entry on rebuild and make "no
    /// policy set" unobservable, closing the #5678 fall-through
    /// (user default, then server default) after a restart. A note
    /// with no record still reads as Public through [`Self::access`].
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::Fold`] when the recorded events do
    /// not fold. Events are validated before they are recorded, so a
    /// log built through this type's methods does not produce this.
    pub fn policies(&self) -> Result<Vec<NotePolicyRecord>, CheckpointError> {
        let mut records = Vec::new();
        for record in self.notes()? {
            if let Some((owner, access)) = self.recorded_access(record.id) {
                records.push(NotePolicyRecord {
                    note: record.id,
                    owner,
                    access,
                });
            }
        }
        Ok(records)
    }

    /// Re-states policies after a rebuild from events (the
    /// restart/sync path): each record replaces the note's seeded
    /// policy. This is a trusted restore of the host's own persisted
    /// snapshot, not a policy change — it takes no author and runs
    /// no admin check — so it refuses corrupt input instead: a
    /// record for a note the log does not have, or naming an owner
    /// other than the note's create event's author. On any error the
    /// policies are unchanged.
    ///
    /// Precedence (#16717 design §5): folded policy events win. A
    /// record for a note whose events fold to a policy must agree
    /// with the folded policy — an agreeing record is accepted and
    /// adds nothing (the fold already carries the policy), and a
    /// disagreeing one is refused, naming the conflict: the two
    /// sources must never disagree silently, and the signed,
    /// replicated source is the one that can be checked. A record
    /// for a note with no policy events applies exactly as before
    /// and forms the authority base for the first policy event
    /// appended afterward.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::UnknownNote`] for a record naming
    /// a note with no create event in the log, and
    /// [`CheckpointError::Note`] for a record naming the wrong owner
    /// or a policy that conflicts with the note's folded policy.
    pub fn seed_policies(
        &mut self,
        policies: Vec<NotePolicyRecord>,
    ) -> Result<(), CheckpointError> {
        let mut candidate = self.policies.clone();
        for record in &policies {
            let (owner, _) = self
                .access(record.note)
                .ok_or(CheckpointError::UnknownNote(record.note))?;
            if record.owner != owner {
                return Err(CheckpointError::Note(NoteError::Field(format!(
                    "policy for note {} names owner {:?}, its create event names {:?}",
                    record.note.to_hex(),
                    record.owner,
                    owner,
                ))));
            }
            if let Ok(Some(folded)) = self.record(record.note) {
                if let Some(effective) = &folded.policy {
                    if *effective != record.access {
                        return Err(CheckpointError::Note(NoteError::Field(format!(
                            "seeded policy for note {} conflicts with the policy folded from its note.set_access events; the folded policy events win",
                            record.note.to_hex(),
                        ))));
                    }
                    // The record agrees with the fold: the events already
                    // carry this policy, so there is nothing to seed.
                    continue;
                }
            }
            candidate.insert(
                record.note,
                NotePolicy {
                    owner,
                    access: record.access.clone(),
                },
            );
        }
        self.policies = candidate;
        Ok(())
    }

    /// Every note in the log, folded, in note ID order.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::Fold`] when the recorded events do
    /// not fold. Events are validated before they are recorded, so a
    /// log built through this type's methods does not produce this.
    pub fn notes(&self) -> Result<Vec<NoteRecord>, CheckpointError> {
        Ok(fold_notes(&self.events)?)
    }

    /// One note's folded record, if the log has its create event.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::Fold`] on the same condition as
    /// [`Self::notes`].
    pub fn record(&self, note: Hash) -> Result<Option<NoteRecord>, CheckpointError> {
        Ok(self.notes()?.into_iter().find(|record| record.id == note))
    }

    /// A note's current heads, in ID order: the revisions no other
    /// revision names as a parent. Empty when the note is unknown.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::Fold`] on the same condition as
    /// [`Self::notes`].
    pub fn heads(&self, note: Hash) -> Result<Vec<Hash>, CheckpointError> {
        Ok(self
            .record(note)?
            .map(|record| record.heads)
            .unwrap_or_default())
    }

    /// Establishes a note in the log: records the `note.create` event
    /// whose ID is the note's stable ID, carrying its first content.
    /// The create is also the note's first revision and its only head.
    /// It records no access policy: the note reads as
    /// [`NoteAccess::Public`] (the Q3 default) until a policy is set
    /// with [`Self::create_with_access`] or [`Self::set_access`] — or
    /// a default applies through [`crate::read_authority`], which
    /// falls a note with no recorded policy through to the user
    /// default, then the server default, before public. Recording
    /// the default here would make "no policy set" unobservable and
    /// the #5678 fall-through unreachable.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::Note`] when the content breaks the
    /// document rules, and [`CheckpointError::Fold`] when the event ID
    /// is already in the log.
    pub fn create(
        &mut self,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
    ) -> Result<NoteRecord, CheckpointError> {
        let op = NoteOp::Create { content };
        check_note_op(CREATE_KIND, &op)?;
        self.append(AppliedNote {
            id: event_id,
            author,
            op,
        })?;
        // A just-created note always folds; should it not, report the
        // note as unknown rather than panic.
        self.record(event_id)?
            .ok_or(CheckpointError::UnknownNote(event_id))
    }

    /// Establishes a note with an access policy (see
    /// [`Self::create`], which records no policy: a note with none
    /// reads as [`NoteAccess::Public`]). The creator is recorded as the
    /// note's owner. The policy is recorded as the note's first
    /// `note.set_access` event (no parents — it builds on the create),
    /// appended atomically with the create: either both events land or
    /// neither does, and the policy then replicates and rebuilds with
    /// the log (#16717).
    ///
    /// # Errors
    ///
    /// The errors of [`Self::create`], and [`CheckpointError::Fold`]
    /// when the policy event does not fold with the create.
    pub fn create_with_access(
        &mut self,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
        access: NoteAccess,
    ) -> Result<NoteRecord, CheckpointError> {
        let create_op = NoteOp::Create { content };
        check_note_op(CREATE_KIND, &create_op)?;
        let policy_op = NoteOp::SetAccess {
            note: event_id,
            access: access.clone(),
            parents: Vec::new(),
        };
        check_note_op(SET_ACCESS_KIND, &policy_op)?;
        let policy_id = mint_policy_event_id(event_id, author, &[], &access);
        let mut candidate = self.events.clone();
        candidate.push(AppliedNote {
            id: event_id,
            author,
            op: create_op,
        });
        candidate.push(AppliedNote {
            id: policy_id,
            author,
            op: policy_op,
        });
        fold_notes(&candidate)?;
        self.events = candidate;
        self.record(event_id)?
            .ok_or(CheckpointError::UnknownNote(event_id))
    }

    /// A note's access policy, and its owner's key. `None` for a
    /// note the log does not have. A note with no recorded policy is
    /// reported with its create event's author as owner and
    /// [`NoteAccess::Public`]. A policy folded from the note's
    /// `note.set_access` events wins over a seeded record for the
    /// same note (#16717 design §5).
    #[must_use]
    pub fn access(&self, note: Hash) -> Option<(AuthorKey, NoteAccess)> {
        let record = self.record(note).ok()??;
        // The owner is the create event's author: the revision whose
        // ID is the note's ID. Revisions are in ID order, so the
        // first sorted revision need not be the create — a later
        // revision's ID may sort before the note's ID.
        let owner = record.revision(note)?.author;
        if let Some(policy) = record.policy {
            return Some((owner, policy));
        }
        if let Some(policy) = self.policies.get(&note) {
            return Some((policy.owner, policy.access.clone()));
        }
        Some((owner, NoteAccess::Public))
    }

    /// A note's recorded access policy, if the log holds one for
    /// it — folded from its policy events, or seeded from the host's
    /// snapshot for a note that has none. `None` both for a note the
    /// log does not have and for a known note with no recorded policy
    /// — unlike [`Self::access`], which reports the latter as
    /// [`NoteAccess::Public`]. Callers that must tell those apart
    /// (the #5678 resolution order in [`crate::read_authority`] falls
    /// a known note with no recorded policy through to the user
    /// default, then the server default) use this; callers that only
    /// need the effective policy use `access`.
    #[must_use]
    pub fn recorded_access(&self, note: Hash) -> Option<(AuthorKey, NoteAccess)> {
        if let Ok(Some(record)) = self.record(note) {
            let owner = record.revision(note)?.author;
            if let Some(policy) = record.policy {
                return Some((owner, policy));
            }
        }
        self.policies
            .get(&note)
            .map(|policy| (policy.owner, policy.access.clone()))
    }

    /// The role `author` effectively holds on `note`: the owner is
    /// always [`NoteRole::Admin`]; on a public note every author
    /// holds [`NoteRole::Write`] (read included); on a scoped note
    /// the best matching grant wins — a direct user grant, or a
    /// group grant the `groups` resolver answers for. `None` when
    /// the author holds nothing on a scoped note, or the note is
    /// unknown. The grant logic lives in
    /// [`crate::read_authority::role_for`]; this applies it to the
    /// note's recorded policy (a note with no recorded policy reads
    /// as [`NoteAccess::Public`] — the full #5678 order, with the
    /// user and server defaults, is [`crate::read_authority::may_read`]).
    #[must_use]
    pub fn effective_role(
        &self,
        note: Hash,
        author: AuthorKey,
        groups: &GroupRoles,
    ) -> Option<NoteRole> {
        let (owner, access) = self.access(note)?;
        crate::read_authority::role_for(owner, &access, author, groups)
    }

    /// Whether `author` may read `note` (any role at all on a
    /// scoped note; everyone on a public one).
    #[must_use]
    pub fn may_read(&self, note: Hash, author: AuthorKey, groups: &GroupRoles) -> bool {
        self.effective_role(note, author, groups).is_some()
    }

    /// Whether `author` may append a revision to `note` (#2048 Q2:
    /// a write grant or better; the owner always may).
    #[must_use]
    pub fn may_append(&self, note: Hash, author: AuthorKey, groups: &GroupRoles) -> bool {
        self.effective_role(note, author, groups)
            .is_some_and(|role| role >= NoteRole::Write)
    }

    /// Replaces a note's access policy. Only an author holding
    /// [`NoteRole::Admin`] on the note — the owner, or an admin
    /// grant — may do this: grant/revoke stays with the owner and
    /// their admins (#2048 Q2).
    ///
    /// The change is appended to the log as a signed `note.set_access`
    /// event naming the note's current policy heads as its parents
    /// (none for a note whose policy was only ever seeded — the event
    /// then builds on the create, restating the policy into the log:
    /// the #16717 migration path), so the new policy replicates and
    /// rebuilds with the note. The append re-checks authority at fold
    /// time against the parent policy state (see
    /// [`crate::notes::fold_notes`]):
    /// the fold sees events alone, so its Admin is the owner or a
    /// direct user Admin grant in that state. Two consequences, both
    /// fail-closed: an author whose Admin comes only through a group
    /// grant passes the resolver check above but their event fails
    /// the fold, and a non-owner admin of a *seeded* policy cannot
    /// author the note's first policy event (the seeded state is not
    /// part of the fold's base state) — the owner restates it, as the
    /// design's migration prescribes. On any error the log is
    /// unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::UnknownNote`] for a note the log
    /// does not have, [`CheckpointError::NotAuthorized`] when `by`
    /// holds less than Admin, and [`CheckpointError::Fold`] when the
    /// policy event fails the fold's authority check.
    pub fn set_access(
        &mut self,
        note: Hash,
        by: AuthorKey,
        access: NoteAccess,
        groups: &GroupRoles,
    ) -> Result<(), CheckpointError> {
        if self.access(note).is_none() {
            return Err(CheckpointError::UnknownNote(note));
        }
        if self.effective_role(note, by, groups) != Some(NoteRole::Admin) {
            return Err(CheckpointError::NotAuthorized { note, author: by });
        }
        let parents = self
            .record(note)?
            .ok_or(CheckpointError::UnknownNote(note))?
            .policy_heads;
        let op = NoteOp::SetAccess {
            note,
            access: access.clone(),
            parents: parents.clone(),
        };
        check_note_op(SET_ACCESS_KIND, &op)?;
        let event_id = mint_policy_event_id(note, by, &parents, &access);
        self.append(AppliedNote {
            id: event_id,
            author: by,
            op,
        })
    }

    /// The append half of the access boundary, shared by the
    /// checked publish paths.
    fn authorize_append(
        &self,
        note: Hash,
        author: AuthorKey,
        groups: &GroupRoles,
    ) -> Result<(), CheckpointError> {
        if self.may_append(note, author, groups) {
            Ok(())
        } else {
            Err(CheckpointError::NotAuthorized { note, author })
        }
    }

    /// [`Self::checkpoint`], gated on the access boundary: the
    /// author must hold a write grant on the note (#2048 Q2).
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::NotAuthorized`] when the author
    /// holds less than [`NoteRole::Write`], and the errors of
    /// [`Self::checkpoint`] otherwise. On any error the log is
    /// unchanged.
    pub fn checkpoint_checked(
        &mut self,
        note: Hash,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
        parents: Vec<Hash>,
        groups: &GroupRoles,
    ) -> Result<NoteRecord, CheckpointError> {
        if self.record(note)?.is_none() {
            return Err(CheckpointError::UnknownNote(note));
        }
        self.authorize_append(note, author, groups)?;
        self.checkpoint(note, event_id, author, content, parents)
    }

    /// [`Self::checkpoint_on_heads`], gated on the access boundary.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::NotAuthorized`] when the author
    /// holds less than [`NoteRole::Write`], and the errors of
    /// [`Self::checkpoint_on_heads`] otherwise.
    pub fn checkpoint_on_heads_checked(
        &mut self,
        note: Hash,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
        groups: &GroupRoles,
    ) -> Result<NoteRecord, CheckpointError> {
        let heads = self.heads(note)?;
        match heads.len() {
            0 => Err(CheckpointError::UnknownNote(note)),
            1 => {
                self.authorize_append(note, author, groups)?;
                self.checkpoint(note, event_id, author, content, heads)
            }
            _ => Err(CheckpointError::ExplicitMergeRequired { note, heads }),
        }
    }

    /// [`Self::merge`], gated on the access boundary: merging is an
    /// append, so it takes the same write grant.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::NotAuthorized`] when the author
    /// holds less than [`NoteRole::Write`], and the errors of
    /// [`Self::merge`] otherwise.
    pub fn merge_checked(
        &mut self,
        note: Hash,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
        groups: &GroupRoles,
    ) -> Result<NoteRecord, CheckpointError> {
        let heads = self.heads(note)?;
        if heads.len() < 2 {
            return Err(CheckpointError::NotConcurrent { note, heads });
        }
        self.authorize_append(note, author, groups)?;
        self.checkpoint(note, event_id, author, content, heads)
    }

    /// Publishes one checkpoint of `note`: a signed revision naming the
    /// parents the caller chose. Naming a head extends it; naming an
    /// older revision forks from it, and the fork is a head of its own —
    /// no checkpoint ever overwrites or retires another session's head.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::UnknownNote`] when the log has no
    /// create event for `note`, [`CheckpointError::Note`] when the
    /// revision breaks the note rules (no parents, a parent named
    /// twice, too many parents, a content rule), and
    /// [`CheckpointError::Fold`] when a parent is not a revision of
    /// this note or the event ID is already in the log. On any error
    /// the log is unchanged.
    pub fn checkpoint(
        &mut self,
        note: Hash,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
        parents: Vec<Hash>,
    ) -> Result<NoteRecord, CheckpointError> {
        if self.record(note)?.is_none() {
            return Err(CheckpointError::UnknownNote(note));
        }
        let op = NoteOp::Revise {
            note,
            content,
            parents,
            proposal: None,
        };
        check_note_op(REVISE_KIND, &op)?;
        self.append(AppliedNote {
            id: event_id,
            author,
            op,
        })?;
        // The note existed before the append, so it still folds; should
        // it not, report it as unknown rather than panic.
        self.record(note)?.ok_or(CheckpointError::UnknownNote(note))
    }

    /// Publishes a checkpoint on the note's current head — the ordinary
    /// save path, for a note with exactly one head.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::ExplicitMergeRequired`], naming the
    /// heads, when the note has more than one head: saving must not
    /// silently join concurrent work. Returns the errors of
    /// [`Self::checkpoint`] otherwise, including
    /// [`CheckpointError::UnknownNote`] for an unknown note (which has
    /// no heads to build on).
    pub fn checkpoint_on_heads(
        &mut self,
        note: Hash,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
    ) -> Result<NoteRecord, CheckpointError> {
        let heads = self.heads(note)?;
        match heads.len() {
            0 => Err(CheckpointError::UnknownNote(note)),
            1 => self.checkpoint(note, event_id, author, content, heads),
            _ => Err(CheckpointError::ExplicitMergeRequired { note, heads }),
        }
    }

    /// Explicitly merges a note's concurrent heads: one revision naming
    /// every current head as its parent, after which the merge is the
    /// note's only head. This is the only operation that retires more
    /// than one head, and it exists only as a deliberate call.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::NotConcurrent`], naming the heads,
    /// when the note has fewer than two heads, and the errors of
    /// [`Self::checkpoint`] otherwise.
    pub fn merge(
        &mut self,
        note: Hash,
        event_id: Hash,
        author: AuthorKey,
        content: DocumentRef,
    ) -> Result<NoteRecord, CheckpointError> {
        let heads = self.heads(note)?;
        if heads.len() < 2 {
            return Err(CheckpointError::NotConcurrent { note, heads });
        }
        self.checkpoint(note, event_id, author, content, heads)
    }

    /// Records one event after proving the whole log still folds with
    /// it; a failed proof records nothing.
    fn append(&mut self, event: AppliedNote) -> Result<(), CheckpointError> {
        let mut candidate = self.events.clone();
        candidate.push(event);
        fold_notes(&candidate)?;
        self.events = candidate;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn hash(byte: u8) -> Hash {
        Hash::from_bytes([byte; 32])
    }

    fn author(byte: u8) -> AuthorKey {
        [byte; 32]
    }

    fn content(bytes: &[u8]) -> DocumentRef {
        DocumentRef::for_bytes("text/markdown", bytes).unwrap()
    }

    #[test]
    fn test_a_checkpoint_chains_on_the_head_and_the_note_id_is_stable() {
        let mut log = NoteCheckpoints::new();
        let created = log.create(hash(10), author(1), content(b"first")).unwrap();
        assert_eq!(created.id, hash(10));
        assert_eq!(created.heads, vec![hash(10)]);

        let saved = log
            .checkpoint_on_heads(hash(10), hash(11), author(1), content(b"second"))
            .unwrap();
        assert_eq!(
            saved.id,
            hash(10),
            "the note ID never becomes a revision ID"
        );
        assert_eq!(saved.revisions.len(), 2);
        assert_eq!(saved.heads, vec![hash(11)]);
        assert_eq!(saved.revision(hash(11)).unwrap().parents, vec![hash(10)]);
        assert!(
            saved
                .revision(hash(11))
                .unwrap()
                .content
                .verify_content(b"second")
                .is_ok()
        );
    }

    #[test]
    fn test_concurrent_checkpoints_stay_two_heads_until_an_explicit_merge() {
        let mut log = NoteCheckpoints::new();
        log.create(hash(10), author(1), content(b"first")).unwrap();
        // Two sessions checkpoint from the same head: neither wins.
        log.checkpoint(
            hash(10),
            hash(11),
            author(1),
            content(b"alice"),
            vec![hash(10)],
        )
        .unwrap();
        let forked = log
            .checkpoint(
                hash(10),
                hash(12),
                author(2),
                content(b"bob"),
                vec![hash(10)],
            )
            .unwrap();
        assert_eq!(forked.heads, vec![hash(11), hash(12)]);

        // The ordinary save path refuses to join them silently, and
        // the refusal changes nothing.
        let err = log
            .checkpoint_on_heads(hash(10), hash(13), author(1), content(b"sneaky"))
            .unwrap_err();
        assert_eq!(
            err,
            CheckpointError::ExplicitMergeRequired {
                note: hash(10),
                heads: vec![hash(11), hash(12)],
            }
        );
        assert_eq!(log.heads(hash(10)).unwrap(), vec![hash(11), hash(12)]);

        // The explicit merge names both heads and becomes the one head.
        let merged = log
            .merge(hash(10), hash(13), author(1), content(b"joined"))
            .unwrap();
        assert_eq!(merged.heads, vec![hash(13)]);
        assert_eq!(
            merged.revision(hash(13)).unwrap().parents,
            vec![hash(11), hash(12)]
        );
        // And a merge with nothing concurrent left is refused.
        assert_eq!(
            log.merge(hash(10), hash(14), author(1), content(b"again"))
                .unwrap_err(),
            CheckpointError::NotConcurrent {
                note: hash(10),
                heads: vec![hash(13)],
            }
        );
    }

    #[test]
    fn test_a_checkpoint_from_a_stale_head_forks_instead_of_overwriting() {
        let mut log = NoteCheckpoints::new();
        log.create(hash(10), author(1), content(b"first")).unwrap();
        log.checkpoint_on_heads(hash(10), hash(11), author(1), content(b"second"))
            .unwrap();
        // A session that never saw revision 11 checkpoints from 10:
        // its work is a second head, not a lost update to 11.
        let forked = log
            .checkpoint(
                hash(10),
                hash(12),
                author(2),
                content(b"offline"),
                vec![hash(10)],
            )
            .unwrap();
        assert_eq!(forked.heads, vec![hash(11), hash(12)]);
    }

    #[test]
    fn test_a_refused_checkpoint_leaves_the_log_unchanged() {
        let mut log = NoteCheckpoints::new();
        log.create(hash(10), author(1), content(b"first")).unwrap();
        let before = log.events().to_vec();
        // A parent that is not a revision of this note.
        assert!(
            log.checkpoint(hash(10), hash(11), author(1), content(b"x"), vec![hash(99)])
                .is_err()
        );
        // No parents at all.
        assert!(
            log.checkpoint(hash(10), hash(11), author(1), content(b"x"), vec![])
                .is_err()
        );
        // An unknown note.
        assert_eq!(
            log.checkpoint_on_heads(hash(77), hash(11), author(1), content(b"x"))
                .unwrap_err(),
            CheckpointError::UnknownNote(hash(77))
        );
        assert_eq!(log.events(), before.as_slice());
        assert_eq!(log.heads(hash(10)).unwrap(), vec![hash(10)]);
    }

    #[test]
    fn test_the_log_rebuilds_from_its_events_with_the_same_heads() {
        let mut log = NoteCheckpoints::new();
        log.create(hash(10), author(1), content(b"first")).unwrap();
        log.checkpoint(
            hash(10),
            hash(11),
            author(1),
            content(b"alice"),
            vec![hash(10)],
        )
        .unwrap();
        log.checkpoint(
            hash(10),
            hash(12),
            author(2),
            content(b"bob"),
            vec![hash(10)],
        )
        .unwrap();
        // Restart/sync: the events alone rebuild the log, and the
        // rebuild does not depend on the order they arrived in.
        let mut reversed = log.events().to_vec();
        reversed.reverse();
        let rebuilt = NoteCheckpoints::from_events(reversed).unwrap();
        assert_eq!(rebuilt.notes().unwrap(), log.notes().unwrap());
        assert_eq!(rebuilt.heads(hash(10)).unwrap(), vec![hash(11), hash(12)]);
    }

    // ------------------------------------------------ access boundary --

    fn scoped_log() -> (NoteCheckpoints, Hash) {
        // Owner 1 creates a note scoped to: user 2 Read, user 3
        // Write, group 9 Write (membership answered by the resolver
        // each test supplies).
        let mut log = NoteCheckpoints::new();
        let access = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::User(author(2)),
                role: NoteRole::Read,
            },
            NoteGrant {
                principal: NotePrincipal::User(author(3)),
                role: NoteRole::Write,
            },
            NoteGrant {
                principal: NotePrincipal::Group(hash(9)),
                role: NoteRole::Write,
            },
        ]);
        let created = log
            .create_with_access(hash(10), author(1), content(b"first"), access)
            .unwrap();
        (log, created.id)
    }

    #[test]
    fn test_public_notes_accept_any_attributed_append() {
        let mut log = NoteCheckpoints::new();
        let created = log.create(hash(10), author(1), content(b"first")).unwrap();
        let groups = GroupRoles::none();
        // Q3 default: public. A stranger's append is a signed,
        // attributed revision — allowed, and recorded under their key.
        let saved = log
            .checkpoint_on_heads_checked(
                created.id,
                hash(11),
                author(7),
                content(b"second"),
                &groups,
            )
            .unwrap();
        assert_eq!(saved.revisions.last().unwrap().author, author(7));
        assert!(log.may_read(created.id, author(8), &groups));
    }

    #[test]
    fn test_scoped_note_refuses_appends_without_a_write_grant() {
        let (mut log, note) = scoped_log();
        let groups = GroupRoles::none();
        let before = log.events().to_vec();

        // A read grant is not a write grant.
        let refused =
            log.checkpoint_on_heads_checked(note, hash(11), author(2), content(b"x"), &groups);
        assert_eq!(
            refused.unwrap_err(),
            CheckpointError::NotAuthorized {
                note,
                author: author(2)
            }
        );
        // No grant at all.
        assert!(matches!(
            log.checkpoint_checked(
                note,
                hash(11),
                author(8),
                content(b"x"),
                vec![note],
                &groups
            ),
            Err(CheckpointError::NotAuthorized { .. })
        ));
        assert_eq!(log.events(), before.as_slice(), "a refusal records nothing");
        assert!(!log.may_read(note, author(8), &groups));
        assert!(log.may_read(note, author(2), &groups));

        // The write-grant user appends; the owner always may.
        log.checkpoint_on_heads_checked(note, hash(11), author(3), content(b"second"), &groups)
            .unwrap();
        log.checkpoint_on_heads_checked(note, hash(12), author(1), content(b"third"), &groups)
            .unwrap();
    }

    #[test]
    fn test_group_grants_resolve_through_the_group_resolver() {
        let (mut log, note) = scoped_log();
        // Author 5 is in group 9 (the resolver says Write); author 6
        // is not in any group.
        let groups = GroupRoles::new(|group, member| {
            if group == hash(9) && member == author(5) {
                Some(NoteRole::Write)
            } else {
                None
            }
        });
        log.checkpoint_on_heads_checked(note, hash(11), author(5), content(b"via group"), &groups)
            .unwrap();
        assert!(matches!(
            log.checkpoint_on_heads_checked(note, hash(12), author(6), content(b"nope"), &groups),
            Err(CheckpointError::NotAuthorized { .. })
        ));
        // A resolver reporting a lesser role than the grant caps at
        // the lesser role: Read in the group does not satisfy a
        // Write grant.
        let lesser = GroupRoles::new(|_, _| Some(NoteRole::Read));
        assert!(!log.may_append(note, author(5), &lesser));
    }

    #[test]
    fn test_policy_changes_take_admin_and_the_owner_retains_it() {
        let (mut log, note) = scoped_log();
        let groups = GroupRoles::none();
        // A write-grant holder cannot re-scope the note.
        assert!(matches!(
            log.set_access(note, author(3), NoteAccess::Public, &groups),
            Err(CheckpointError::NotAuthorized { .. })
        ));
        // The owner can: opening the note up makes a stranger's
        // append lawful.
        log.set_access(note, author(1), NoteAccess::Public, &groups)
            .unwrap();
        log.checkpoint_on_heads_checked(note, hash(11), author(8), content(b"now public"), &groups)
            .unwrap();
        // An admin grant holder can re-scope too.
        log.set_access(
            note,
            author(1),
            NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User(author(4)),
                role: NoteRole::Admin,
            }]),
            &groups,
        )
        .unwrap();
        log.set_access(note, author(4), NoteAccess::Public, &groups)
            .unwrap();
    }

    #[test]
    fn test_merge_checked_enforces_the_boundary() {
        let (mut log, note) = scoped_log();
        let groups = GroupRoles::none();
        // Fork the note into two heads with the raw graph appends
        // (two granted writers working from the same head).
        log.checkpoint(note, hash(11), author(3), content(b"a"), vec![note])
            .unwrap();
        log.checkpoint(note, hash(12), author(1), content(b"b"), vec![note])
            .unwrap();
        assert_eq!(log.heads(note).unwrap().len(), 2);
        // A read-grant holder cannot merge; a write-grant holder can.
        assert!(matches!(
            log.merge_checked(note, hash(13), author(2), content(b"merged"), &groups),
            Err(CheckpointError::NotAuthorized { .. })
        ));
        let merged = log
            .merge_checked(note, hash(13), author(3), content(b"merged"), &groups)
            .unwrap();
        assert_eq!(merged.heads, vec![hash(13)]);
    }

    #[test]
    fn test_a_scoped_policy_survives_a_restart_rebuild() {
        // Oracle: a restart rebuilds the log from its durable form,
        // and the access boundary must hold exactly as before the
        // restart — a scoped note must not silently reopen to public.
        let (log, note) = scoped_log();
        let groups = GroupRoles::none();
        assert!(!log.may_append(note, author(8), &groups));

        // Restart/sync: the events alone rebuild the log. Since
        // #16717 the policy travels as a note.set_access event, so
        // the boundary already holds before any seeding; the
        // snapshot then re-states an agreeing record, which the
        // precedence rule accepts without changing anything.
        let events = log.events().to_vec();
        let policies = log.policies().unwrap();
        let mut rebuilt = NoteCheckpoints::from_events(events).unwrap();
        assert!(!rebuilt.may_append(note, author(8), &groups));
        rebuilt.seed_policies(policies).unwrap();

        assert!(!rebuilt.may_append(note, author(8), &groups));
        assert!(rebuilt.may_append(note, author(3), &groups));
        assert!(rebuilt.may_read(note, author(2), &groups));
        rebuilt
            .checkpoint_on_heads_checked(note, hash(11), author(3), content(b"second"), &groups)
            .unwrap();
        assert!(matches!(
            rebuilt.checkpoint_on_heads_checked(
                note,
                hash(12),
                author(8),
                content(b"nope"),
                &groups
            ),
            Err(CheckpointError::NotAuthorized { .. })
        ));
    }

    #[test]
    fn test_seed_policies_refuses_unknown_notes_and_wrong_owners() {
        let (log, note) = scoped_log();
        let events = log.events().to_vec();
        let mut rebuilt = NoteCheckpoints::from_events(events).unwrap();
        // Since #16717 the rebuild holds the note's policy from the
        // fold alone: the snapshot reports it, recorded_access names
        // it, and access() enforces it — no seeding involved.
        let unseeded = rebuilt.policies().unwrap();
        assert_eq!(unseeded, log.policies().unwrap());
        assert_eq!(rebuilt.recorded_access(note), log.recorded_access(note));
        assert_eq!(rebuilt.access(note).unwrap().0, author(1));
        // A policy for a note the rebuilt log does not have: the
        // host seeded policies before events, or the wrong log.
        let unknown = NotePolicyRecord {
            note: hash(77),
            owner: author(1),
            access: NoteAccess::Public,
        };
        assert_eq!(
            rebuilt.seed_policies(vec![unknown]).unwrap_err(),
            CheckpointError::UnknownNote(hash(77))
        );
        // A policy naming anyone but the create author is corrupt
        // input, not a transfer of ownership.
        let wrong_owner = NotePolicyRecord {
            note,
            owner: author(2),
            access: NoteAccess::Public,
        };
        assert!(matches!(
            rebuilt.seed_policies(vec![wrong_owner]).unwrap_err(),
            CheckpointError::Note(_)
        ));
        // Either refusal leaves the policies exactly as they were.
        assert_eq!(rebuilt.policies().unwrap(), unseeded);
        // And the correct snapshot still re-states the boundary.
        rebuilt.seed_policies(log.policies().unwrap()).unwrap();
        assert_eq!(rebuilt.policies().unwrap(), log.policies().unwrap());
    }

    // ------------------------------------------------ policy events --

    fn applied_set_access(
        id: u8,
        note: u8,
        by: u8,
        access: NoteAccess,
        parents: &[u8],
    ) -> AppliedNote {
        AppliedNote {
            id: hash(id),
            author: author(by),
            op: NoteOp::SetAccess {
                note: hash(note),
                access,
                parents: parents.iter().map(|parent| hash(*parent)).collect(),
            },
        }
    }

    fn user_grant(who: u8, role: NoteRole) -> NoteGrant {
        NoteGrant {
            principal: NotePrincipal::User(author(who)),
            role,
        }
    }

    #[test]
    fn test_create_with_access_records_the_policy_as_the_first_policy_event() {
        let (log, note) = scoped_log();
        // Two events: the create, then the first policy event building
        // on it (no parents), signed by the creator.
        assert_eq!(log.events().len(), 2);
        let policy_event = &log.events()[1];
        let NoteOp::SetAccess {
            note: named,
            parents,
            ..
        } = &policy_event.op
        else {
            panic!("the second event is the policy event");
        };
        assert_eq!(*named, note);
        assert_eq!(parents, &Vec::<Hash>::new());
        assert_eq!(policy_event.author, author(1));
        assert_eq!(
            policy_event.id,
            mint_policy_event_id(note, author(1), &[], &log.access(note).unwrap().1)
        );
        // A plain create records no policy event and no policy (the Q3
        // default is untouched): one event, no record.
        let mut plain = NoteCheckpoints::new();
        let created = plain
            .create(hash(10), author(1), content(b"first"))
            .unwrap();
        assert_eq!(plain.events().len(), 1);
        assert_eq!(plain.recorded_access(created.id), None);
    }

    #[test]
    fn test_set_access_appends_a_policy_event_and_the_rebuild_enforces_it() {
        let (mut log, note) = scoped_log();
        let groups = GroupRoles::none();
        let heads_before = log.record(note).unwrap().unwrap().policy_heads;
        assert_eq!(heads_before.len(), 1);

        // The owner opens the note: one policy event is appended,
        // naming the previous head as its parent, and the live log
        // enforces the new policy at once.
        log.set_access(note, author(1), NoteAccess::Public, &groups)
            .unwrap();
        assert_eq!(log.events().len(), 3);
        let appended = log.events().last().unwrap();
        let NoteOp::SetAccess {
            access, parents, ..
        } = &appended.op
        else {
            panic!("set_access appends a policy event");
        };
        assert_eq!(*access, NoteAccess::Public);
        assert_eq!(*parents, heads_before);
        assert!(log.may_append(note, author(8), &groups));

        // A rebuild from the events alone enforces exactly the same
        // policy — no snapshot, no seeding (#16752 acceptance: a log
        // rebuilt from events alone enforces a scoped note policy
        // exactly as the live log did; here the policy is the opened
        // one, and re-scoping rebuilds the same way).
        let mut rebuilt = NoteCheckpoints::from_events(log.events().to_vec()).unwrap();
        assert_eq!(rebuilt.access(note), log.access(note));
        assert!(rebuilt.may_append(note, author(8), &groups));
        rebuilt
            .set_access(
                note,
                author(1),
                NoteAccess::Scoped(vec![user_grant(3, NoteRole::Write)]),
                &groups,
            )
            .unwrap();
        assert!(!rebuilt.may_append(note, author(8), &groups));
        let rescoped = NoteCheckpoints::from_events(rebuilt.events().to_vec()).unwrap();
        assert_eq!(rescoped.access(note), rebuilt.access(note));
        assert!(!rescoped.may_append(note, author(8), &groups));
        assert!(rescoped.may_append(note, author(3), &groups));
    }

    #[test]
    fn test_a_forged_policy_event_fails_a_rebuild() {
        // #16752 acceptance: a note.set_access event signed by a
        // non-Admin under its parent policy state fails the fold —
        // here, a peer's forged event poisons the rebuild, loudly.
        let (log, note) = scoped_log();
        let mut events = log.events().to_vec();
        let head = log.record(note).unwrap().unwrap().policy_heads[0];
        events.push(AppliedNote {
            id: hash(42),
            author: author(8),
            op: NoteOp::SetAccess {
                note,
                access: NoteAccess::Public,
                parents: vec![head],
            },
        });
        assert!(matches!(
            NoteCheckpoints::from_events(events),
            Err(CheckpointError::Fold(
                NoteFoldError::UnauthorizedPolicy { .. }
            ))
        ));
    }

    #[test]
    fn test_concurrent_policy_heads_rebuild_to_the_restrictive_merge() {
        // #16752 acceptance: two concurrent policy heads fold to the
        // restrictive merge on every peer, and an explicit join
        // restores a single head with its stated policy.
        let note = hash(10);
        let events = vec![
            AppliedNote {
                id: note,
                author: author(1),
                op: NoteOp::Create {
                    content: content(b"first"),
                },
            },
            applied_set_access(
                20,
                10,
                1,
                NoteAccess::Scoped(vec![user_grant(2, NoteRole::Admin)]),
                &[],
            ),
            applied_set_access(
                21,
                10,
                1,
                NoteAccess::Scoped(vec![user_grant(3, NoteRole::Read)]),
                &[20],
            ),
            applied_set_access(
                22,
                10,
                2,
                NoteAccess::Scoped(vec![user_grant(4, NoteRole::Read)]),
                &[20],
            ),
        ];
        let mut log = NoteCheckpoints::from_events(events).unwrap();
        let groups = GroupRoles::none();
        // The merge keeps each head's grants: both readers may read,
        // neither may append, and the owner still may.
        assert!(log.may_read(note, author(3), &groups));
        assert!(log.may_read(note, author(4), &groups));
        assert!(!log.may_append(note, author(3), &groups));
        assert!(log.may_append(note, author(1), &groups));
        // Order does not matter: the reversed event set folds the same.
        let mut reversed = log.events().to_vec();
        reversed.reverse();
        let rebuilt = NoteCheckpoints::from_events(reversed).unwrap();
        assert_eq!(rebuilt.access(note), log.access(note));

        // The join: set_access names both current heads (the fold's
        // policy_heads) and its stated policy becomes the policy.
        assert_eq!(
            log.record(note).unwrap().unwrap().policy_heads,
            vec![hash(21), hash(22)]
        );
        log.set_access(note, author(1), NoteAccess::Public, &groups)
            .unwrap();
        assert_eq!(log.record(note).unwrap().unwrap().policy_heads.len(), 1);
        assert_eq!(log.access(note).unwrap().1, NoteAccess::Public);
    }

    #[test]
    fn test_a_disagreeing_seed_is_refused_and_an_unmigrated_seed_still_restores() {
        // #16752 acceptance (§5 precedence): a seeded record that
        // disagrees with folded policy events is refused, naming the
        // conflict; a seeded record for an unmigrated note still
        // restores as today.
        let (log, note) = scoped_log();
        let mut rebuilt = NoteCheckpoints::from_events(log.events().to_vec()).unwrap();
        let disagreeing = NotePolicyRecord {
            note,
            owner: author(1),
            access: NoteAccess::Public,
        };
        assert!(matches!(
            rebuilt.seed_policies(vec![disagreeing]).unwrap_err(),
            CheckpointError::Note(_)
        ));
        // The refusal changed nothing: the folded policy still holds.
        assert_eq!(rebuilt.access(note), log.access(note));

        // An unmigrated note: created plain, policy only in the
        // host's snapshot. Seeding restores it exactly as before.
        let mut host = NoteCheckpoints::new();
        let plain = host
            .create(hash(30), author(1), content(b"plain"))
            .unwrap()
            .id;
        let groups = GroupRoles::none();
        assert!(host.may_append(plain, author(8), &groups));
        host.seed_policies(vec![NotePolicyRecord {
            note: plain,
            owner: author(1),
            access: NoteAccess::Scoped(vec![user_grant(3, NoteRole::Write)]),
        }])
        .unwrap();
        assert!(!host.may_append(plain, author(8), &groups));
        assert!(host.may_append(plain, author(3), &groups));

        // And the migration path: the owner's first set_access on the
        // seeded note restates the policy as a policy event (no
        // parents), after which the events alone carry it.
        host.set_access(plain, author(1), NoteAccess::Public, &groups)
            .unwrap();
        let from_events = NoteCheckpoints::from_events(host.events().to_vec()).unwrap();
        assert_eq!(from_events.access(plain).unwrap().1, NoteAccess::Public);
        assert_eq!(
            from_events
                .record(plain)
                .unwrap()
                .unwrap()
                .policy_heads
                .len(),
            1
        );
    }

    #[test]
    fn test_restored_owner_comes_from_the_create_event_not_the_first_sorted_revision() {
        // A revision whose ID sorts before the note's create event ID,
        // by another author: the fold lists it first, but the owner is
        // still the create event's author.
        let mut log = NoteCheckpoints::new();
        let note = log
            .create(hash(10), author(1), content(b"first"))
            .unwrap()
            .id;
        log.checkpoint(note, hash(9), author(2), content(b"earlier id"), vec![note])
            .unwrap();
        assert_eq!(
            log.notes().unwrap()[0].revisions.first().unwrap().author,
            author(2),
            "the fixture really does put another author's revision first"
        );
        let groups = GroupRoles::none();
        // The live log names the creator through access(): a note
        // with no recorded policy falls back to its create event's
        // author, and the snapshot carries no record for it.
        assert_eq!(log.access(note).unwrap().0, author(1));
        assert_eq!(log.policies().unwrap(), [] as [NotePolicyRecord; 0]);

        // Restart: the events rebuild the log with no policies, and
        // the snapshot for a plain note is empty — the owner still
        // comes from the create event, never from the first sorted
        // revision.
        let events = log.events().to_vec();
        let policies = log.policies().unwrap();
        let rebuilt = NoteCheckpoints::from_events(events.clone()).unwrap();
        assert_eq!(rebuilt.access(note).unwrap().0, author(1));
        assert_eq!(rebuilt.policies().unwrap(), [] as [NotePolicyRecord; 0]);
        let restored = NoteCheckpoints::from_events_with_policies(events, policies).unwrap();
        assert_eq!(restored.access(note).unwrap().0, author(1));
        assert!(restored.may_append(note, author(1), &groups));
        // And the two-step seeding path accepts the same snapshot.
        let mut reseeded = NoteCheckpoints::from_events(log.events().to_vec()).unwrap();
        reseeded.seed_policies(log.policies().unwrap()).unwrap();
        assert_eq!(reseeded.policies().unwrap(), log.policies().unwrap());
    }

    #[test]
    fn test_policies_snapshot_serializes_for_the_host_to_persist() {
        let (log, _) = scoped_log();
        let policies = log.policies().unwrap();
        let json = serde_json::to_string(&policies).unwrap();
        let restored: Vec<NotePolicyRecord> = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, policies);
    }

    #[test]
    fn test_policies_snapshots_only_recorded_policies() {
        // A scoped note and a plain note: the snapshot carries one
        // record — the scoped note's. The plain note reads as Public
        // through access() but contributes no record, so a rebuild
        // re-states nothing for it and its fall-through survives.
        let (mut log, scoped) = scoped_log();
        let plain = log
            .create(hash(20), author(1), content(b"plain"))
            .unwrap()
            .id;
        let policies = log.policies().unwrap();
        assert_eq!(policies.len(), 1);
        assert_eq!(policies[0].note, scoped);
        assert_eq!(log.recorded_access(plain), None);

        let rebuilt =
            NoteCheckpoints::from_events_with_policies(log.events().to_vec(), policies).unwrap();
        assert_eq!(rebuilt.recorded_access(scoped), log.recorded_access(scoped));
        assert_eq!(rebuilt.recorded_access(plain), None);
        assert_eq!(rebuilt.policies().unwrap(), log.policies().unwrap());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn hash_from_u64(v: u64) -> Hash {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&v.to_le_bytes());
        Hash::from_bytes(bytes)
    }

    fn author_from_u8(v: u8) -> AuthorKey {
        [v; 32]
    }

    fn doc(bytes: &[u8]) -> DocumentRef {
        DocumentRef::for_bytes("text/markdown", bytes).unwrap()
    }

    fn arb_role() -> impl Strategy<Value = NoteRole> {
        prop_oneof![
            Just(NoteRole::Read),
            Just(NoteRole::Write),
            Just(NoteRole::Admin),
        ]
    }

    proptest! {
        #[test]
        fn prop_linear_checkpoint_chain_preserves_single_head_and_note_id(
            payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 1..=12),
            owner_byte in 1u8..=250u8,
        ) {
            let mut log = NoteCheckpoints::new();
            let note_id = hash_from_u64(1);
            let owner = author_from_u8(owner_byte);

            let created = log.create(note_id, owner, doc(&payloads[0])).unwrap();
            prop_assert_eq!(created.id, note_id);
            prop_assert_eq!(created.heads, vec![note_id]);

            let mut last_id = note_id;
            for (idx, body) in payloads.iter().enumerate().skip(1) {
                let rev_id = hash_from_u64((idx as u64) + 1);
                let rec = log
                    .checkpoint_on_heads(note_id, rev_id, owner, doc(body))
                    .unwrap();
                prop_assert_eq!(rec.id, note_id);
                prop_assert_eq!(rec.revisions.len(), idx + 1);
                prop_assert_eq!(rec.heads.clone(), vec![rev_id]);
                prop_assert_eq!(rec.revision(rev_id).unwrap().parents.clone(), vec![last_id]);
                prop_assert!(rec.revision(rev_id).unwrap().content.verify_content(body).is_ok());
                last_id = rev_id;
            }
            prop_assert_eq!(log.heads(note_id).unwrap(), vec![last_id]);
        }

        #[test]
        fn prop_concurrent_forks_require_explicit_merge_and_merge_collapses_heads(
            fanout in 2usize..=6usize,
            owner_byte in 1u8..=200u8,
        ) {
            let mut log = NoteCheckpoints::new();
            let note_id = hash_from_u64(100);
            let owner = author_from_u8(owner_byte);
            log.create(note_id, owner, doc(b"root")).unwrap();

            let mut expected_heads = Vec::with_capacity(fanout);
            for i in 0..fanout {
                let fork_id = hash_from_u64(200 + i as u64);
                let author = author_from_u8(owner_byte.wrapping_add(i as u8));
                let body = format!("fork-{i}");
                log.checkpoint(note_id, fork_id, author, doc(body.as_bytes()), vec![note_id])
                    .unwrap();
                expected_heads.push(fork_id);
            }
            expected_heads.sort();

            prop_assert_eq!(log.heads(note_id).unwrap(), expected_heads.clone());

            let before_events = log.events().to_vec();
            let refused = log.checkpoint_on_heads(
                note_id,
                hash_from_u64(900),
                owner,
                doc(b"implicit-join"),
            );
            prop_assert_eq!(
                refused,
                Err(CheckpointError::ExplicitMergeRequired {
                    note: note_id,
                    heads: expected_heads.clone(),
                })
            );
            prop_assert_eq!(log.events(), before_events.as_slice());

            let merge_id = hash_from_u64(901);
            let merged = log.merge(note_id, merge_id, owner, doc(b"merged")).unwrap();
            prop_assert_eq!(merged.heads.clone(), vec![merge_id]);
            prop_assert_eq!(merged.revision(merge_id).unwrap().parents.clone(), expected_heads);

            let second_merge = log.merge(note_id, hash_from_u64(902), owner, doc(b"again"));
            prop_assert_eq!(
                second_merge,
                Err(CheckpointError::NotConcurrent {
                    note: note_id,
                    heads: vec![merge_id],
                })
            );
        }

        #[test]
        fn prop_from_events_rebuild_is_order_independent(
            seed in any::<u64>(),
            fork_count in 2usize..=5usize,
            body in prop::collection::vec(any::<u8>(), 0..32),
        ) {
            let mut log = NoteCheckpoints::new();
            let owner = author_from_u8(1);
            let writer = author_from_u8(2);
            let note_a = hash_from_u64(10);
            let note_b = hash_from_u64(20);

            log.create_with_access(
                note_a,
                owner,
                doc(&body),
                NoteAccess::Scoped(vec![NoteGrant {
                    principal: NotePrincipal::User(writer),
                    role: NoteRole::Write,
                }]),
            )
            .unwrap();
            log.create(note_b, owner, doc(b"plain")).unwrap();

            for i in 0..fork_count {
                log.checkpoint(
                    note_a,
                    hash_from_u64(100 + i as u64),
                    writer,
                    doc(b"branch"),
                    vec![note_a],
                )
                .unwrap();
            }
            log.merge(note_a, hash_from_u64(500), owner, doc(b"joined"))
                .unwrap();
            log.checkpoint_on_heads(note_b, hash_from_u64(501), owner, doc(b"b2"))
                .unwrap();

            let mut permuted = log.events().to_vec();
            // Deterministic Fisher-Yates shuffle driven by proptest seed.
            let mut state = seed.wrapping_add(1);
            for i in (1..permuted.len()).rev() {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let j = (state as usize) % (i + 1);
                permuted.swap(i, j);
            }

            let rebuilt = NoteCheckpoints::from_events(permuted).unwrap();
            prop_assert_eq!(rebuilt.notes().unwrap(), log.notes().unwrap());
            prop_assert_eq!(rebuilt.heads(note_a).unwrap(), log.heads(note_a).unwrap());
            prop_assert_eq!(rebuilt.heads(note_b).unwrap(), log.heads(note_b).unwrap());
            prop_assert_eq!(rebuilt.policies().unwrap(), log.policies().unwrap());
        }

        #[test]
        fn prop_policy_record_serde_and_seed_policies_roundtrip(
            owner_byte in 1u8..=100u8,
            grantee_byte in 101u8..=200u8,
            role in arb_role(),
        ) {
            let mut log = NoteCheckpoints::new();
            let owner = author_from_u8(owner_byte);
            let grantee = author_from_u8(grantee_byte);
            let scoped_note = hash_from_u64(1);
            let plain_note = hash_from_u64(2);

            let access = NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User(grantee),
                role,
            }]);
            log.create_with_access(scoped_note, owner, doc(b"scoped"), access.clone())
                .unwrap();
            log.create(plain_note, owner, doc(b"plain")).unwrap();

            let policies = log.policies().unwrap();
            prop_assert_eq!(policies.len(), 1);
            prop_assert_eq!(policies[0].note, scoped_note);
            prop_assert_eq!(log.recorded_access(plain_note), None);
            prop_assert_eq!(log.access(plain_note), Some((owner, NoteAccess::Public)));

            let json = serde_json::to_string(&policies).unwrap();
            let decoded: Vec<NotePolicyRecord> = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded.clone(), policies);

            let rebuilt =
                NoteCheckpoints::from_events_with_policies(log.events().to_vec(), decoded)
                    .unwrap();
            prop_assert_eq!(rebuilt.policies().unwrap(), log.policies().unwrap());
            prop_assert_eq!(rebuilt.recorded_access(plain_note), None);
            prop_assert_eq!(rebuilt.access(scoped_note), Some((owner, access)));
        }

        #[test]
        fn prop_seed_policies_rejects_wrong_owner_and_folded_conflict_atomically(
            owner_byte in 1u8..=100u8,
            other_byte in 101u8..=200u8,
        ) {
            let mut log = NoteCheckpoints::new();
            let owner = author_from_u8(owner_byte);
            let wrong_owner = author_from_u8(other_byte);
            let note_id = hash_from_u64(42);
            let folded_access = NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User(wrong_owner),
                role: NoteRole::Read,
            }]);
            log.create_with_access(note_id, owner, doc(b"init"), folded_access)
                .unwrap();

            let before_policies = log.policies().unwrap();
            let before_events = log.events().to_vec();

            // Wrong owner must be rejected without mutating state.
            let wrong_owner_res = log.seed_policies(vec![NotePolicyRecord {
                note: note_id,
                owner: wrong_owner,
                access: NoteAccess::Public,
            }]);
            prop_assert!(matches!(wrong_owner_res, Err(CheckpointError::Note(_))));
            prop_assert_eq!(log.policies().unwrap(), before_policies.clone());
            prop_assert_eq!(log.events(), before_events.as_slice());

            // Conflicting access against folded policy must be rejected without mutating state.
            let conflict_res = log.seed_policies(vec![NotePolicyRecord {
                note: note_id,
                owner,
                access: NoteAccess::Public,
            }]);
            prop_assert!(matches!(conflict_res, Err(CheckpointError::Note(_))));
            prop_assert_eq!(log.policies().unwrap(), before_policies);
            prop_assert_eq!(log.events(), before_events.as_slice());
        }

        #[test]
        fn prop_access_control_owner_and_scoped_roles_enforced(
            base in 1u8..=200u8,
            body in prop::collection::vec(any::<u8>(), 0..32),
        ) {
            let owner = author_from_u8(base);
            let reader = author_from_u8(base.wrapping_add(1));
            let writer = author_from_u8(base.wrapping_add(2));
            let admin = author_from_u8(base.wrapping_add(3));
            let outsider = author_from_u8(base.wrapping_add(4));
            let groups = GroupRoles::none();

            let mut log = NoteCheckpoints::new();
            let note_id = hash_from_u64(7);
            log.create_with_access(
                note_id,
                owner,
                doc(&body),
                NoteAccess::Scoped(vec![
                    NoteGrant { principal: NotePrincipal::User(reader), role: NoteRole::Read },
                    NoteGrant { principal: NotePrincipal::User(writer), role: NoteRole::Write },
                    NoteGrant { principal: NotePrincipal::User(admin), role: NoteRole::Admin },
                ]),
            )
            .unwrap();

            prop_assert_eq!(log.effective_role(note_id, owner, &groups), Some(NoteRole::Admin));
            prop_assert!(log.may_read(note_id, reader, &groups));
            prop_assert!(!log.may_append(note_id, reader, &groups));
            prop_assert!(log.may_append(note_id, writer, &groups));
            prop_assert!(!log.may_read(note_id, outsider, &groups));
            prop_assert!(!log.may_append(note_id, outsider, &groups));

            let before = log.events().to_vec();
            for denied in [reader, outsider] {
                prop_assert_eq!(
                    log.checkpoint_checked(note_id, hash_from_u64(50), denied, doc(b"no"), vec![note_id], &groups),
                    Err(CheckpointError::NotAuthorized { note: note_id, author: denied })
                );
                prop_assert_eq!(
                    log.checkpoint_on_heads_checked(note_id, hash_from_u64(51), denied, doc(b"no"), &groups),
                    Err(CheckpointError::NotAuthorized { note: note_id, author: denied })
                );
            }
            for non_admin in [reader, writer, outsider] {
                prop_assert_eq!(
                    log.set_access(note_id, non_admin, NoteAccess::Public, &groups),
                    Err(CheckpointError::NotAuthorized { note: note_id, author: non_admin })
                );
            }
            prop_assert_eq!(log.events(), before.as_slice());

            // Writer can checkpoint; admin can update policy.
            log.checkpoint_on_heads_checked(note_id, hash_from_u64(60), writer, doc(b"ok"), &groups)
                .unwrap();
            log.set_access(note_id, admin, NoteAccess::Public, &groups)
                .unwrap();
            prop_assert_eq!(log.access(note_id), Some((owner, NoteAccess::Public)));
        }

        #[test]
        fn prop_group_role_resolution_gates_checked_appends(
            group_seed in 1u64..=1000u64,
            member_role in prop::option::of(arb_role()),
        ) {
            let owner = author_from_u8(1);
            let member = author_from_u8(2);
            let group_id = hash_from_u64(group_seed);
            let note_id = hash_from_u64(2000 + group_seed);

            let mut log = NoteCheckpoints::new();
            log.create_with_access(
                note_id,
                owner,
                doc(b"group-note"),
                NoteAccess::Scoped(vec![NoteGrant {
                    principal: NotePrincipal::Group(group_id),
                    role: NoteRole::Write,
                }]),
            )
            .unwrap();

            let groups = GroupRoles::new(move |g, m| {
                if g == group_id && m == member {
                    member_role
                } else {
                    None
                }
            });

            let can_read = member_role.is_some();
            let can_write = member_role.is_some_and(|r| r >= NoteRole::Write);
            prop_assert_eq!(log.may_read(note_id, member, &groups), can_read);
            prop_assert_eq!(log.may_append(note_id, member, &groups), can_write);

            let res = log.checkpoint_on_heads_checked(
                note_id,
                hash_from_u64(3000 + group_seed),
                member,
                doc(b"group-edit"),
                &groups,
            );
            if can_write {
                prop_assert!(res.is_ok());
            } else {
                prop_assert_eq!(
                    res,
                    Err(CheckpointError::NotAuthorized { note: note_id, author: member })
                );
            }
        }

        #[test]
        fn prop_unknown_note_operations_fail_cleanly_without_mutation(
            missing_seed in 10u64..=10_000u64,
            caller_byte in 1u8..=250u8,
        ) {
            let mut log = NoteCheckpoints::new();
            let missing = hash_from_u64(missing_seed);
            let caller = author_from_u8(caller_byte);
            let groups = GroupRoles::none();

            prop_assert_eq!(log.access(missing), None);
            prop_assert_eq!(log.recorded_access(missing), None);
            prop_assert_eq!(log.heads(missing).unwrap(), Vec::<Hash>::new());
            prop_assert_eq!(
                log.checkpoint(missing, hash_from_u64(1), caller, doc(b"x"), vec![missing]),
                Err(CheckpointError::UnknownNote(missing))
            );
            prop_assert_eq!(
                log.checkpoint_checked(missing, hash_from_u64(1), caller, doc(b"x"), vec![missing], &groups),
                Err(CheckpointError::UnknownNote(missing))
            );
            prop_assert_eq!(
                log.checkpoint_on_heads(missing, hash_from_u64(1), caller, doc(b"x")),
                Err(CheckpointError::UnknownNote(missing))
            );
            prop_assert_eq!(
                log.checkpoint_on_heads_checked(missing, hash_from_u64(1), caller, doc(b"x"), &groups),
                Err(CheckpointError::UnknownNote(missing))
            );
            prop_assert_eq!(
                log.set_access(missing, caller, NoteAccess::Public, &groups),
                Err(CheckpointError::UnknownNote(missing))
            );
            prop_assert_eq!(
                log.seed_policies(vec![NotePolicyRecord {
                    note: missing,
                    owner: caller,
                    access: NoteAccess::Public,
                }]),
                Err(CheckpointError::UnknownNote(missing))
            );
            prop_assert!(log.events().is_empty());
        }
    }
}
