//! Notes as signed events: a stable logical identity over an immutable revision graph
//! (#3814, Phase 1 of the #2048 Zettelkasten design).
//!
//! A note is not one event. A `note.create` event establishes the note: its event ID is the
//! note's stable ID, distinct from every revision ID and independent of any filename or
//! alias. A `note.revise` event is one immutable revision: it names the note it revises, the
//! verified blob content it carries (a [`DocumentRef`], as a `document.put` names its
//! content), and the causal parent revision IDs it builds on.
//!
//! Concurrent revisions are distinct heads: nothing picks a winner. A merge is an explicit
//! `note.revise` that names both heads as its parents. [`fold_notes`] folds applied note
//! events into per-note history and heads; its output is sorted by ID at every level, so it
//! is the same whatever order the events arrived in.
//!
//! A third kind, `note.set_access`, carries the note's access policy in the log itself
//! (#16717), folded by the same fold under the authority and restrictive-merge rules its
//! variant documents: a policy that travels with the events cannot be silently reopened
//! by a rebuild that never saw a snapshot.
//!
//! Existing `document.put` events are untouched: a note is a new kind pair, not a document
//! with extra rules. Deletion and erasure are out of this phase (the #2048 Q1 decision), and
//! no note operation removes anything.

use std::collections::{HashMap, HashSet};

use p2panda_core::Hash;
use serde::{Deserialize, Serialize};

use crate::chat_anchor::ObjectRef;
use crate::documents::DocumentRef;
use crate::thread_resolution::AcceptingEdit;
use id_core::waiting::AuthorKey;

/// The kind of a `note.create` event, as the header's `kind` names it. The event's own ID is
/// the note's stable ID.
pub const CREATE_KIND: &str = "note.create";

/// The kind of a `note.revise` event, which names its note, its content, and its causal
/// parent revisions in its header.
pub const REVISE_KIND: &str = "note.revise";

/// The kind of a `note.set_access` event, which names its note, the access policy it sets,
/// and the policy events it supersedes in its header (#16717: a note's access policy
/// replicates with its log as signed policy events, folded by [`fold_notes`] under the
/// authority and merge rules of the design record
/// `doc/2026-11-29T11-21-07Z_design_note-access-policy-replication/` §3).
pub const SET_ACCESS_KIND: &str = "note.set_access";

/// The most parent revisions one `note.revise` may name. A merge of more heads than this is
/// several merges.
pub const MAX_PARENTS: usize = 32;

/// What a principal may do with a note, least to most (#2048 Q3's own ladder for notes:
/// read, write, admin). This is the note layer's vocabulary, deliberately separate from
/// the group layer's wider `Role`: a group resolver maps its roles onto these three
/// (Read -> Read, Write/Manage -> Write, Admin -> Admin) when it answers for a group
/// grant. The vocabulary lives here, with the note operations that carry it
/// ([`NoteOp::SetAccess`]), and [`crate::note_checkpoints`] re-exports it at its
/// historical path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NoteRole {
    /// May read the note's content.
    Read,
    /// May append revisions to the note.
    Write,
    /// May append, and may change the note's access policy.
    Admin,
}

/// Who a grant names: one account key, or a group (whose members' roles a group
/// resolver answers for at the checkpoint layer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotePrincipal {
    /// A single account, by its key.
    User(AuthorKey),
    /// A group, by its ID.
    Group(Hash),
}

/// One access grant on a note: a principal and what it may do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteGrant {
    /// Who the grant names.
    pub principal: NotePrincipal,
    /// What the named principal may do.
    pub role: NoteRole,
}

/// A note's access policy (#2048 Q3, ledger shared-notes-read-3819: notes are public by
/// default, or read/write/admin to one or more groups and users).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteAccess {
    /// Public by default: anyone may read the note, and anyone may append a revision —
    /// appends are signed, so a public append is still an attributed revision, never a
    /// silent overwrite (#2048 Q2).
    #[default]
    Public,
    /// Scoped: only the listed grants (and the note's owner, who is always Admin) hold
    /// any access. An author with no grant at or above the needed role is refused.
    Scoped(Vec<NoteGrant>),
}

impl NoteAccess {
    /// The restrictive merge of two concurrent policy heads (#16717 design §3): the
    /// policy both heads agree to enforce, and nothing looser. `Public` survives only
    /// when every head is `Public`; otherwise the merge is `Scoped` with, per
    /// principal, the *minimum* role granted by any head that grants it (a principal
    /// granted by only some heads keeps the minimum of those grants; a principal no
    /// head grants is ungranted). A concurrent loosening therefore never takes effect
    /// until it is the sole head, and a concurrent tightening is never lost. The merge
    /// is commutative and associative, so every peer folding the same heads computes
    /// the same policy. Grants are returned in principal order (users by key, then
    /// groups by ID), so the merged value is identical on every peer.
    #[must_use]
    pub fn restrictive_merge(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Public, Self::Public) => Self::Public,
            (Self::Public, Self::Scoped(grants)) | (Self::Scoped(grants), Self::Public) => {
                Self::Scoped(grants.clone())
            }
            (Self::Scoped(left), Self::Scoped(right)) => {
                let mut merged: Vec<NoteGrant> = Vec::with_capacity(left.len() + right.len());
                for grant in left.iter().chain(right.iter()) {
                    match merged
                        .iter_mut()
                        .find(|held| held.principal == grant.principal)
                    {
                        Some(held) => held.role = held.role.min(grant.role),
                        None => merged.push(grant.clone()),
                    }
                }
                merged.sort_by_key(|grant| principal_key(&grant.principal));
                Self::Scoped(merged)
            }
        }
    }

    /// Whether this policy directly grants `author` [`NoteRole::Admin`] by a user
    /// grant. Group-mediated admin is a resolver question the fold cannot answer (it
    /// folds events alone, with no group state), so the fold's authority check uses
    /// this plus ownership; see [`fold_notes`].
    #[must_use]
    pub fn grants_admin_directly(&self, author: AuthorKey) -> bool {
        match self {
            Self::Public => false,
            Self::Scoped(grants) => grants.iter().any(|grant| {
                grant.principal == NotePrincipal::User(author) && grant.role == NoteRole::Admin
            }),
        }
    }
}

/// A deterministic order for principals in a merged grant list: users first (by key),
/// then groups (by ID).
fn principal_key(principal: &NotePrincipal) -> (u8, [u8; 32]) {
    match principal {
        NotePrincipal::User(key) => (0, *key),
        NotePrincipal::Group(id) => (1, *id.as_bytes()),
    }
}

/// Mints the event ID of a `note.set_access` event from the transition it records:
/// the note, its signer, the policy heads it supersedes, and the policy it sets. The
/// ID is a pure function of the transition — the same discipline the host's checkpoint
/// IDs follow — so a policy append needs no separate ID supply, and the same
/// transition can never be minted twice from two states: after it lands, the note's
/// policy heads have changed, so a repeat names different parents.
#[must_use]
pub fn mint_policy_event_id(
    note: Hash,
    author: AuthorKey,
    parents: &[Hash],
    access: &NoteAccess,
) -> Hash {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"note.set_access\0");
    bytes.extend_from_slice(note.as_bytes());
    bytes.extend_from_slice(&author);
    let mut parents = parents.to_vec();
    parents.sort_by_key(|parent| *parent.as_bytes());
    parents.dedup();
    bytes.extend_from_slice(&(parents.len() as u64).to_le_bytes());
    for parent in &parents {
        bytes.extend_from_slice(parent.as_bytes());
    }
    match access {
        NoteAccess::Public => bytes.push(0),
        NoteAccess::Scoped(grants) => {
            bytes.push(1);
            bytes.extend_from_slice(&(grants.len() as u64).to_le_bytes());
            for grant in grants {
                match grant.principal {
                    NotePrincipal::User(key) => {
                        bytes.push(0);
                        bytes.extend_from_slice(&key);
                    }
                    NotePrincipal::Group(id) => {
                        bytes.push(1);
                        bytes.extend_from_slice(id.as_bytes());
                    }
                }
                bytes.push(match grant.role {
                    NoteRole::Read => 0,
                    NoteRole::Write => 1,
                    NoteRole::Admin => 2,
                });
            }
        }
    }
    Hash::digest(&bytes)
}

/// What a note event does. The kind of the event says which form the operation takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteOp {
    /// Establishes a note with its first content. The carrying event's ID is the note's ID,
    /// and the event is also the note's first revision, with no parents.
    Create {
        /// The note's first content, named by hash and size as a blob.
        content: DocumentRef,
    },
    /// Adds one immutable revision to an existing note.
    Revise {
        /// The note's stable ID: the ID of its `note.create` event.
        note: Hash,
        /// This revision's content, named by hash and size as a blob.
        content: DocumentRef,
        /// The revisions this one builds on: at least one, none repeated. A first revision
        /// names the note's create event; a merge names every head it joins.
        parents: Vec<Hash>,
        /// The change proposal this revision accepts, by its event ID (#7849, decision
        /// record `doc/2026-11-08_decision_id5874_thread_resolution.md` §3–§4). Acceptance
        /// is the edit itself: the citation lives inside the signed revision, so it cannot
        /// be asserted after the fact. Absent for an ordinary revision, and then absent
        /// from the encoding, so revisions made before it read the same.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proposal: Option<Hash>,
    },
    /// Sets a note's access policy: the full replacement policy, carried in the log
    /// itself so the policy replicates and rebuilds with the note (#16717).
    SetAccess {
        /// The note's stable ID: the ID of its `note.create` event.
        note: Hash,
        /// The note's new access policy: a full replacement, not a patch — the same
        /// value the checkpoint layer's `set_access` takes.
        access: NoteAccess,
        /// The policy events this one supersedes: empty for a note's first policy
        /// event (which then builds on the create event), else the current policy
        /// head(s) — the causal-parent discipline revisions apply, applied to the
        /// policy chain. An event naming *all* current heads joins them and restores
        /// a single head with exactly its stated policy.
        parents: Vec<Hash>,
    },
}

impl NoteOp {
    /// The content the operation names, when it names any: a policy event carries a
    /// policy, not content, and reports `None`.
    #[must_use]
    pub const fn content(&self) -> Option<&DocumentRef> {
        match self {
            Self::Create { content } | Self::Revise { content, .. } => Some(content),
            Self::SetAccess { .. } => None,
        }
    }
}

/// Why a note operation was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoteError {
    /// The operation is not the one the event's kind names.
    #[error("a {kind:?} event carries the wrong note operation")]
    KindMismatch {
        /// The kind of the event.
        kind: String,
    },
    /// A field breaks a limit or a content rule.
    #[error("{0}")]
    Field(String),
}

/// Whether `kind` is a note kind, so its event carries a note operation.
#[must_use]
pub fn is_note_kind(kind: &str) -> bool {
    kind == CREATE_KIND || kind == REVISE_KIND || kind == SET_ACCESS_KIND
}

/// Checks a note operation against the kind of the event that carries it.
///
/// # Errors
///
/// Returns [`NoteError::KindMismatch`] when the operation is not the one `kind` names.
/// Returns [`NoteError::Field`] when the named content breaks [`DocumentRef::check`], or a
/// revision names no parents, more than [`MAX_PARENTS`] parents, or a parent twice, or a
/// policy event names more than [`MAX_PARENTS`] parents or a parent twice (a policy event
/// may name no parents: it is then the note's first).
pub fn check_note_op(kind: &str, op: &NoteOp) -> Result<(), NoteError> {
    match (kind, op) {
        (CREATE_KIND, NoteOp::Create { content }) => {
            content
                .check()
                .map_err(|err| NoteError::Field(err.to_string()))?;
            Ok(())
        }
        (
            REVISE_KIND,
            NoteOp::Revise {
                content, parents, ..
            },
        ) => {
            content
                .check()
                .map_err(|err| NoteError::Field(err.to_string()))?;
            if parents.is_empty() {
                return Err(NoteError::Field(
                    "a revision names at least one parent".to_owned(),
                ));
            }
            if parents.len() > MAX_PARENTS {
                return Err(NoteError::Field(format!(
                    "a revision names {} parents, it may name at most {MAX_PARENTS}",
                    parents.len()
                )));
            }
            let mut seen = HashSet::with_capacity(parents.len());
            if !parents.iter().all(|parent| seen.insert(parent)) {
                return Err(NoteError::Field(
                    "a revision names a parent twice".to_owned(),
                ));
            }
            Ok(())
        }
        (SET_ACCESS_KIND, NoteOp::SetAccess { parents, .. }) => {
            // A policy event may name no parents — it is then the note's first,
            // building on the create — but never more than the parent cap, and
            // never one parent twice.
            if parents.len() > MAX_PARENTS {
                return Err(NoteError::Field(format!(
                    "a policy event names {} parents, it may name at most {MAX_PARENTS}",
                    parents.len()
                )));
            }
            let mut seen = HashSet::with_capacity(parents.len());
            if !parents.iter().all(|parent| seen.insert(parent)) {
                return Err(NoteError::Field(
                    "a policy event names a parent twice".to_owned(),
                ));
            }
            Ok(())
        }
        _ => Err(NoteError::KindMismatch {
            kind: kind.to_owned(),
        }),
    }
}

/// An applied note event, as the fold reads it: its ID, its signer, and its operation.
///
/// Serializable so a host can persist the log's events alongside the
/// policy snapshot and rebuild the log from them after a restart
/// (#3819): the events are the durable form of the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppliedNote {
    /// The event's ID. For a `note.create`, this is also the note's stable ID.
    pub id: Hash,
    /// The key that signed the event.
    pub author: AuthorKey,
    /// What the event does.
    pub op: NoteOp,
}

/// One immutable revision of a note, as the fold records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisionRecord {
    /// The revision's ID: the ID of the event that made it. For the first revision this is
    /// the note's own ID.
    pub id: Hash,
    /// The key that signed the revision's event.
    pub author: AuthorKey,
    /// The content the revision names. Bytes fetched for it are checked with
    /// [`DocumentRef::verify_content`] before they are used.
    pub content: DocumentRef,
    /// The revisions this one builds on, in ID order. Empty only for the first revision:
    /// the note's create.
    pub parents: Vec<Hash>,
    /// The change proposal this revision accepts, as its signed event cites it. Never set
    /// on the create.
    pub proposal: Option<Hash>,
}

/// A note in the store: its stable ID, every revision folded so far, and its current heads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRecord {
    /// The note's stable ID: the ID of its `note.create` event. It is not any later
    /// revision's ID, and it does not depend on a filename or alias.
    pub id: Hash,
    /// Every revision of the note, in revision ID order. The create is
    /// the revision whose ID is the note's ID — not necessarily the
    /// first: a later revision's ID may sort before the note's ID.
    pub revisions: Vec<RevisionRecord>,
    /// The revisions no other revision names as a parent, in ID order. Concurrent
    /// revisions are all heads until an explicit merge revision names them.
    pub heads: Vec<Hash>,
    /// The note's effective access policy as folded from its `note.set_access`
    /// events (#16717): `None` when the log holds no policy event for the note (the
    /// note then has no *recorded* policy — the checkpoint layer reads it as public,
    /// the Q3 default, or falls it through the #5678 defaults). With one policy head
    /// this is that head's stated policy; with concurrent heads it is their
    /// restrictive merge ([`NoteAccess::restrictive_merge`]).
    pub policy: Option<NoteAccess>,
    /// The note's current policy heads, in ID order: the `note.set_access` events no
    /// other policy event names as a parent. Empty exactly when `policy` is `None`.
    pub policy_heads: Vec<Hash>,
}

impl NoteRecord {
    /// The revision with ID `id`, if this note has it.
    #[must_use]
    pub fn revision(&self, id: Hash) -> Option<&RevisionRecord> {
        self.revisions.iter().find(|revision| revision.id == id)
    }

    /// The note as an object a thread or a proposal names: its stable ID and the key that
    /// created it.
    #[must_use]
    pub fn object(&self) -> Option<ObjectRef> {
        self.revision(self.id)
            .map(|create| ObjectRef::new(self.id, create.author))
    }

    /// The revisions of this note that accept a change proposal, as the thread fold
    /// (`thread_resolution::project_threads`) reads them, in revision ID order. Only an
    /// admitted revision is here, so only a writer's edit can accept (record §4); the
    /// fold then checks that the cited proposal is about this note.
    #[must_use]
    pub fn accepting_edits(&self) -> Vec<AcceptingEdit> {
        let Some(object) = self.object() else {
            return Vec::new();
        };
        self.revisions
            .iter()
            .filter_map(|revision| {
                revision.proposal.map(|proposal| AcceptingEdit {
                    id: revision.id,
                    author: revision.author,
                    object,
                    proposal,
                })
            })
            .collect()
    }
}

/// Every revision of every note that accepts a change proposal, note by note in ID order:
/// the edits half of the thread fold's input.
#[must_use]
pub fn accepting_edits(notes: &[NoteRecord]) -> Vec<AcceptingEdit> {
    notes.iter().flat_map(NoteRecord::accepting_edits).collect()
}

/// Why a set of applied note events could not be folded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoteFoldError {
    /// Two applied events share one ID.
    #[error("two applied note events share the ID {0}")]
    DuplicateEvent(Hash),
    /// A revision names a note with no applied create event.
    #[error("revision {revision} names note {note}, which has no create event")]
    UnknownNote {
        /// The revision that names the missing note.
        revision: Hash,
        /// The note it names.
        note: Hash,
    },
    /// A revision names a parent that is not any note event in the fold.
    #[error("revision {revision} names parent {parent}, which is not a note event")]
    UnknownParent {
        /// The revision that names the missing parent.
        revision: Hash,
        /// The parent it names.
        parent: Hash,
    },
    /// A revision names a parent that is a revision of a different note.
    #[error("revision {revision} names parent {parent}, a revision of note {note}")]
    ParentOfAnotherNote {
        /// The revision that names the foreign parent.
        revision: Hash,
        /// The parent it names.
        parent: Hash,
        /// The note the parent belongs to.
        note: Hash,
    },
    /// A revision graph contains a cycle, so its revisions cannot be folded causally.
    #[error("revision {revision} names parent {parent} in a cycle")]
    CyclicParent {
        /// A revision in the cycle.
        revision: Hash,
        /// The present, same-note revision it is waiting on.
        parent: Hash,
    },
    /// A policy event names a parent that is not a policy event of its note: policy
    /// parents are the policy chain's own events, never revisions or the create.
    #[error(
        "policy event {event} names parent {parent}, which is not a policy event of note {note}"
    )]
    PolicyParentNotPolicy {
        /// The policy event naming the wrong parent.
        event: Hash,
        /// The parent it names.
        parent: Hash,
        /// The note the policy event belongs to.
        note: Hash,
    },
    /// A policy event's author held no Admin under the policy state its named
    /// parents produce, so the event is a forgery against the note's policy chain
    /// and the fold refuses the whole set (#16717 design §3: a fold that silently
    /// skipped a forged policy event would also silently skip a genuine one
    /// delivered in the same batch).
    #[error(
        "policy event {event} on note {note} is signed by {author:?}, who held no admin under its parent policy state"
    )]
    UnauthorizedPolicy {
        /// The refused policy event.
        event: Hash,
        /// The note it tried to re-scope.
        note: Hash,
        /// The key that signed it.
        author: AuthorKey,
    },
}

/// Folds applied note events into one record per note, in note ID order.
///
/// A revision is folded only once every parent it names is folded, so the result does not
/// depend on the order `events` are given in. Revisions and heads are in ID order. Policy
/// events fold by the same causal discipline over the note's policy chain, with the
/// fold-time authority check of [`NoteFoldError::UnauthorizedPolicy`], and land on the
/// record as its folded policy and policy heads.
///
/// # Errors
///
/// Returns [`NoteFoldError`] when two events share an ID, a revision names a note with no
/// create event in the set, or a revision names a parent that is unknown or belongs to
/// another note. Returns [`NoteFoldError::CyclicParent`] when revisions form a cycle.
/// A policy event naming an unknown parent fails the same way; one naming a parent that
/// is not a policy event of its note returns [`NoteFoldError::PolicyParentNotPolicy`],
/// one whose author held no Admin under its parent policy state returns
/// [`NoteFoldError::UnauthorizedPolicy`], and a cycle in the policy chain returns
/// [`NoteFoldError::CyclicParent`].
pub fn fold_notes(events: &[AppliedNote]) -> Result<Vec<NoteRecord>, NoteFoldError> {
    let mut by_id: HashMap<Hash, &AppliedNote> = HashMap::with_capacity(events.len());
    for event in events {
        if by_id.insert(event.id, event).is_some() {
            return Err(NoteFoldError::DuplicateEvent(event.id));
        }
    }
    // The note each event belongs to, by the event's ID. A create belongs to
    // the note it establishes: itself.
    let mut owner: HashMap<Hash, Hash> = HashMap::with_capacity(events.len());
    for event in events {
        match &event.op {
            NoteOp::Create { .. } => {
                owner.insert(event.id, event.id);
            }
            NoteOp::Revise { note, .. } | NoteOp::SetAccess { note, .. } => {
                owner.insert(event.id, *note);
            }
        }
    }
    let mut notes: Vec<NoteRecord> = Vec::new();
    for event in events {
        let NoteOp::Create { content } = &event.op else {
            continue;
        };
        let note_id = event.id;
        let mut revisions: Vec<RevisionRecord> = vec![RevisionRecord {
            id: note_id,
            author: event.author,
            content: content.clone(),
            parents: Vec::new(),
            proposal: None,
        }];
        let mut folded: HashSet<Hash> = HashSet::from([note_id]);
        let mut pending: Vec<&AppliedNote> = events
            .iter()
            .filter(|candidate| {
                matches!(&candidate.op, NoteOp::Revise { note, .. } if *note == note_id)
            })
            .collect();
        pending.sort_by_key(|candidate| *candidate.id.as_bytes());
        // A revision folds once its parents have folded; the pending list is re-scanned in
        // ID order until it is empty or nothing more can fold.
        while !pending.is_empty() {
            let mut progressed = false;
            let mut rest: Vec<&AppliedNote> = Vec::with_capacity(pending.len());
            for candidate in pending {
                let NoteOp::Revise {
                    content,
                    parents,
                    proposal,
                    ..
                } = &candidate.op
                else {
                    continue;
                };
                for parent in parents {
                    match owner.get(parent) {
                        None => {
                            return Err(NoteFoldError::UnknownParent {
                                revision: candidate.id,
                                parent: *parent,
                            });
                        }
                        Some(parent_note) if *parent_note != note_id => {
                            return Err(NoteFoldError::ParentOfAnotherNote {
                                revision: candidate.id,
                                parent: *parent,
                                note: *parent_note,
                            });
                        }
                        _ => {}
                    }
                }
                if parents.iter().all(|parent| folded.contains(parent)) {
                    let mut named = parents.clone();
                    named.sort_by_key(|parent| *parent.as_bytes());
                    revisions.push(RevisionRecord {
                        id: candidate.id,
                        author: candidate.author,
                        content: content.clone(),
                        parents: named,
                        proposal: *proposal,
                    });
                    folded.insert(candidate.id);
                    progressed = true;
                } else {
                    rest.push(candidate);
                }
            }
            if !progressed {
                // Every remaining revision waits on a parent this note's fold never
                // produces: the first such parent in ID order names the failure.
                let stuck = rest[0];
                let NoteOp::Revise { parents, .. } = &stuck.op else {
                    unreachable!("pending holds only revise events");
                };
                let parent = parents
                    .iter()
                    .find(|parent| !folded.contains(parent))
                    .copied()
                    .unwrap_or(stuck.id);
                return Err(NoteFoldError::CyclicParent {
                    revision: stuck.id,
                    parent,
                });
            }
            pending = rest;
        }
        revisions.sort_by_key(|revision| *revision.id.as_bytes());
        let named_as_parent: HashSet<Hash> = revisions
            .iter()
            .flat_map(|revision| revision.parents.iter().copied())
            .collect();
        let heads: Vec<Hash> = revisions
            .iter()
            .map(|revision| revision.id)
            .filter(|id| !named_as_parent.contains(id))
            .collect();
        // The note's policy chain folds alongside its revisions (#16717 design §3):
        // a policy event folds only once its named parents have folded, and only if
        // its author held Admin under the policy state those parents produce — the
        // owner always qualifies; anyone else needs a direct Admin grant in that
        // state (the fold sees events alone, so group-mediated admin is checked at
        // append time by the checkpoint layer's resolver, never here). The base
        // state for a first policy event (no parents) is the create itself: public,
        // owner-admin.
        let mut policy_events: Vec<&AppliedNote> = events
            .iter()
            .filter(|candidate| {
                matches!(&candidate.op, NoteOp::SetAccess { note, .. } if *note == note_id)
            })
            .collect();
        policy_events.sort_by_key(|candidate| *candidate.id.as_bytes());
        for policy_event in &policy_events {
            let NoteOp::SetAccess { parents, .. } = &policy_event.op else {
                unreachable!("policy events hold only set-access operations");
            };
            for parent in parents {
                match by_id.get(parent).map(|held| &held.op) {
                    None => {
                        return Err(NoteFoldError::UnknownParent {
                            revision: policy_event.id,
                            parent: *parent,
                        });
                    }
                    Some(NoteOp::SetAccess { note, .. }) if *note == note_id => {}
                    Some(_) => {
                        return Err(NoteFoldError::PolicyParentNotPolicy {
                            event: policy_event.id,
                            parent: *parent,
                            note: note_id,
                        });
                    }
                }
            }
        }
        let mut folded_policy: HashMap<Hash, NoteAccess> = HashMap::new();
        let mut pending_policy = policy_events.clone();
        while !pending_policy.is_empty() {
            let mut progressed = false;
            let mut rest: Vec<&AppliedNote> = Vec::with_capacity(pending_policy.len());
            for candidate in pending_policy {
                let NoteOp::SetAccess {
                    access, parents, ..
                } = &candidate.op
                else {
                    unreachable!("policy events hold only set-access operations");
                };
                if parents
                    .iter()
                    .all(|parent| folded_policy.contains_key(parent))
                {
                    let parent_state: Option<NoteAccess> = parents
                        .iter()
                        .map(|parent| folded_policy[parent].clone())
                        .reduce(|merged, next| merged.restrictive_merge(&next));
                    let authorized = candidate.author == event.author
                        || parent_state
                            .as_ref()
                            .is_some_and(|state| state.grants_admin_directly(candidate.author));
                    if !authorized {
                        return Err(NoteFoldError::UnauthorizedPolicy {
                            event: candidate.id,
                            note: note_id,
                            author: candidate.author,
                        });
                    }
                    folded_policy.insert(candidate.id, access.clone());
                    progressed = true;
                } else {
                    rest.push(candidate);
                }
            }
            if !progressed {
                // Every remaining policy event waits on a parent this note's policy
                // fold never produces: a cycle in the policy chain.
                let stuck = rest[0];
                let NoteOp::SetAccess { parents, .. } = &stuck.op else {
                    unreachable!("policy events hold only set-access operations");
                };
                let parent = parents
                    .iter()
                    .find(|parent| !folded_policy.contains_key(parent))
                    .copied()
                    .unwrap_or(stuck.id);
                return Err(NoteFoldError::CyclicParent {
                    revision: stuck.id,
                    parent,
                });
            }
            pending_policy = rest;
        }
        let policy_named_as_parent: HashSet<Hash> = policy_events
            .iter()
            .flat_map(|policy_event| match &policy_event.op {
                NoteOp::SetAccess { parents, .. } => parents.iter().copied().collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect();
        let policy_heads: Vec<Hash> = policy_events
            .iter()
            .map(|policy_event| policy_event.id)
            .filter(|id| !policy_named_as_parent.contains(id))
            .collect();
        let policy: Option<NoteAccess> = policy_heads
            .iter()
            .map(|head| folded_policy[head].clone())
            .reduce(|merged, next| merged.restrictive_merge(&next));
        notes.push(NoteRecord {
            id: note_id,
            revisions,
            heads,
            policy,
            policy_heads,
        });
    }
    // A revise or policy event whose note has no create in the set was never
    // visited above.
    for event in events {
        let named_note = match &event.op {
            NoteOp::Revise { note, .. } | NoteOp::SetAccess { note, .. } => Some(*note),
            NoteOp::Create { .. } => None,
        };
        if let Some(note) = named_note {
            if !matches!(
                by_id.get(&note).map(|create| &create.op),
                Some(NoteOp::Create { .. })
            ) {
                return Err(NoteFoldError::UnknownNote {
                    revision: event.id,
                    note,
                });
            }
        }
    }
    notes.sort_by_key(|note| *note.id.as_bytes());
    Ok(notes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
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

    fn create(id: u8, bytes: &[u8]) -> AppliedNote {
        AppliedNote {
            id: hash(id),
            author: author(1),
            op: NoteOp::Create {
                content: content(bytes),
            },
        }
    }

    fn revise(id: u8, note: u8, bytes: &[u8], parents: &[u8]) -> AppliedNote {
        AppliedNote {
            id: hash(id),
            author: author(1),
            op: NoteOp::Revise {
                note: hash(note),
                content: content(bytes),
                parents: parents.iter().map(|parent| hash(*parent)).collect(),
                proposal: None,
            },
        }
    }

    #[test]
    fn test_the_note_id_is_the_create_event_and_revisions_chain_under_it() {
        let events = vec![
            create(10, b"first"),
            revise(11, 10, b"second", &[10]),
            revise(12, 10, b"third", &[11]),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(notes.len(), 1);
        let note = &notes[0];
        // The stable ID is the create event's, not any revision's.
        assert_eq!(note.id, hash(10));
        assert_eq!(note.revisions.len(), 3);
        assert_eq!(note.heads, vec![hash(12)]);
        let second = note.revision(hash(11)).unwrap();
        assert_eq!(second.parents, vec![hash(10)]);
        // The revision's content is verified the document way: the bytes it names pass,
        // other bytes do not.
        assert!(second.content.verify_content(b"second").is_ok());
        assert!(second.content.verify_content(b"tampered").is_err());
    }

    fn accept(id: u8, note: u8, bytes: &[u8], parents: &[u8], proposal: Hash) -> AppliedNote {
        let mut event = revise(id, note, bytes, parents);
        event.author = author(2);
        if let NoteOp::Revise {
            proposal: cited, ..
        } = &mut event.op
        {
            *cited = Some(proposal);
        }
        event
    }

    #[test]
    fn test_a_revision_citing_a_proposal_is_an_accepting_edit_on_the_note() {
        let proposal = hash(90);
        let events = vec![
            create(10, b"first"),
            revise(11, 10, b"second", &[10]),
            accept(12, 10, b"proposed", &[11], proposal),
        ];
        let notes = fold_notes(&events).unwrap();
        let note = &notes[0];
        assert_eq!(note.revision(hash(10)).unwrap().proposal, None);
        assert_eq!(note.revision(hash(11)).unwrap().proposal, None);
        assert_eq!(note.revision(hash(12)).unwrap().proposal, Some(proposal));
        let object = note.object().unwrap();
        assert_eq!(object, ObjectRef::new(hash(10), author(1)));
        assert_eq!(
            note.accepting_edits(),
            vec![AcceptingEdit {
                id: hash(12),
                author: author(2),
                object,
                proposal,
            }]
        );
        assert_eq!(accepting_edits(&notes), note.accepting_edits());
    }

    #[test]
    fn test_the_thread_fold_accepts_a_proposal_on_the_note_it_cites() {
        use crate::chat::{ChatLink, ChatLinkKind};
        use crate::thread_resolution::{
            ChatProposal, ProposalState, ThreadAuthority, ThreadEvent, ThreadEventRecord,
            project_threads,
        };

        struct Writers;
        impl ThreadAuthority for Writers {
            fn may_resolve(&self, _thread: &Hash, _author: &AuthorKey) -> bool {
                true
            }
            fn may_write(&self, _object: &ObjectRef, author: &AuthorKey) -> bool {
                *author == [2; 32]
            }
        }

        let note_object = ObjectRef::new(hash(10), author(1));
        let other_object = ObjectRef::new(hash(20), author(1));
        let propose = |id: u8, object: ObjectRef| ThreadEventRecord {
            id: hash(id),
            author: author(3),
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Proposal(ChatProposal {
                object,
                base: hash(10),
                content: ChatLink {
                    kind: ChatLinkKind::Blob,
                    hash: hash(id + 1),
                    author: author(3),
                    hint: None,
                },
                thread: hash(50),
                supersedes: None,
            }),
        };
        // Revision 12 cites proposal 90, which is about this note; revision
        // 13 cites proposal 92, which is about another object, so it does
        // not accept it.
        let events = vec![
            create(10, b"first"),
            accept(12, 10, b"proposed", &[10], hash(90)),
            accept(13, 10, b"elsewhere", &[12], hash(92)),
        ];
        let notes = fold_notes(&events).unwrap();
        let projection = project_threads(
            [propose(90, note_object), propose(92, other_object)],
            accepting_edits(&notes),
            &Writers,
        );
        let state = |id: u8| {
            projection
                .proposals
                .iter()
                .find(|record| record.id == hash(id))
                .unwrap()
                .state
        };
        assert_eq!(state(90), ProposalState::Accepted);
        assert_eq!(state(92), ProposalState::Proposed);
    }

    #[test]
    fn test_an_ordinary_revision_encodes_as_it_did_before_the_citation() {
        let op = revise(11, 10, b"second", &[10]).op;
        let text = serde_json::to_string(&op).unwrap();
        assert!(!text.contains("proposal"), "{text}");
        // An encoding from before the field reads back with no citation.
        assert_eq!(serde_json::from_str::<NoteOp>(&text).unwrap(), op);
        let cited = accept(12, 10, b"proposed", &[11], hash(90)).op;
        let text = serde_json::to_string(&cited).unwrap();
        assert!(text.contains("proposal"), "{text}");
        assert_eq!(serde_json::from_str::<NoteOp>(&text).unwrap(), cited);
    }

    #[test]
    fn test_concurrent_revisions_stay_heads_until_an_explicit_merge() {
        let base = vec![
            create(10, b"first"),
            revise(11, 10, b"branch a", &[10]),
            revise(12, 10, b"branch b", &[10]),
        ];
        let notes = fold_notes(&base).unwrap();
        assert_eq!(notes[0].heads, vec![hash(11), hash(12)]);
        let mut merged = base.clone();
        merged.push(revise(13, 10, b"merged", &[12, 11]));
        let notes = fold_notes(&merged).unwrap();
        assert_eq!(notes[0].heads, vec![hash(13)]);
        // The merge names both heads as its parents, in ID order.
        assert_eq!(
            notes[0].revision(hash(13)).unwrap().parents,
            vec![hash(11), hash(12)]
        );
    }

    #[test]
    fn test_the_fold_is_the_same_whatever_order_events_arrive_in() {
        let events = vec![
            create(10, b"first"),
            revise(12, 10, b"third", &[11]),
            revise(11, 10, b"second", &[10]),
            create(20, b"other"),
            revise(21, 20, b"other second", &[20]),
        ];
        let forward = fold_notes(&events).unwrap();
        let mut reversed = events.clone();
        reversed.reverse();
        assert_eq!(forward, fold_notes(&reversed).unwrap());
        assert_eq!(forward.len(), 2);
    }

    #[test]
    fn test_malformed_operations_are_refused() {
        let good = content(b"x");
        // A create kind carrying a revise operation, and the reverse.
        assert!(matches!(
            check_note_op(
                CREATE_KIND,
                &NoteOp::Revise {
                    note: hash(1),
                    content: good.clone(),
                    parents: vec![hash(1)],
                    proposal: None,
                }
            ),
            Err(NoteError::KindMismatch { .. })
        ));
        assert!(matches!(
            check_note_op(
                REVISE_KIND,
                &NoteOp::Create {
                    content: good.clone()
                }
            ),
            Err(NoteError::KindMismatch { .. })
        ));
        // No parents, a parent twice, and too many parents.
        for parents in [
            Vec::new(),
            vec![hash(1), hash(1)],
            (0..=MAX_PARENTS)
                .map(|n| hash(u8::try_from(n % 251).unwrap()))
                .collect(),
        ] {
            assert!(matches!(
                check_note_op(
                    REVISE_KIND,
                    &NoteOp::Revise {
                        note: hash(1),
                        content: good.clone(),
                        parents,
                        proposal: None,
                    }
                ),
                Err(NoteError::Field(_))
            ));
        }
        // Content that breaks the document rules: an empty media type.
        let bad = DocumentRef {
            media_type: String::new(),
            content: Hash::digest(b"x"),
            size: 1,
        };
        assert!(matches!(
            check_note_op(CREATE_KIND, &NoteOp::Create { content: bad }),
            Err(NoteError::Field(_))
        ));
    }

    #[test]
    fn test_the_fold_refuses_unknown_notes_parents_and_foreign_parents() {
        // A revision of a note that was never created.
        assert_eq!(
            fold_notes(&[revise(11, 99, b"x", &[99])]),
            Err(NoteFoldError::UnknownNote {
                revision: hash(11),
                note: hash(99),
            })
        );
        // A revision naming a parent that is not a note event at all.
        assert_eq!(
            fold_notes(&[create(10, b"a"), revise(11, 10, b"x", &[77])]),
            Err(NoteFoldError::UnknownParent {
                revision: hash(11),
                parent: hash(77),
            })
        );
        // A revision naming another note's create as its parent.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                create(20, b"b"),
                revise(11, 10, b"x", &[20]),
            ]),
            Err(NoteFoldError::ParentOfAnotherNote {
                revision: hash(11),
                parent: hash(20),
                note: hash(20),
            })
        );
    }

    fn set_access(id: u8, note: u8, by: u8, access: NoteAccess, parents: &[u8]) -> AppliedNote {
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

    fn grant(who: u8, role: NoteRole) -> NoteGrant {
        NoteGrant {
            principal: NotePrincipal::User(author(who)),
            role,
        }
    }

    #[test]
    fn test_a_policy_event_folds_to_the_notes_recorded_policy() {
        // The owner scopes the note with its first policy event; the fold —
        // events alone, no snapshot — carries the policy on the record.
        let scoped = NoteAccess::Scoped(vec![grant(2, NoteRole::Read)]);
        let events = vec![
            create(10, b"first"),
            set_access(20, 10, 1, scoped.clone(), &[]),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(notes[0].policy, Some(scoped));
        assert_eq!(notes[0].policy_heads, vec![hash(20)]);
        // A note with no policy event folds with no recorded policy.
        let notes = fold_notes(&[create(10, b"first")]).unwrap();
        assert_eq!(notes[0].policy, None);
        assert_eq!(notes[0].policy_heads, Vec::<Hash>::new());
        // A policy operation carries no content.
        assert_eq!(events[1].op.content(), None);
        assert!(events[0].op.content().is_some());
    }

    #[test]
    fn test_a_forged_policy_event_fails_the_fold() {
        // Author 2 holds no grant at all: their policy event is a forgery
        // against the note's (public, owner-admin) base state, and the fold
        // refuses the whole set rather than skipping the event.
        let forged = vec![
            create(10, b"first"),
            set_access(20, 10, 2, NoteAccess::Public, &[]),
        ];
        assert_eq!(
            fold_notes(&forged),
            Err(NoteFoldError::UnauthorizedPolicy {
                event: hash(20),
                note: hash(10),
                author: author(2),
            })
        );
        // An admin grant in the parent policy state does authorize: the
        // owner grants author 2 Admin, and author 2's successor event,
        // building on that policy event, folds.
        let granted = NoteAccess::Scoped(vec![grant(2, NoteRole::Admin)]);
        let events = vec![
            create(10, b"first"),
            set_access(20, 10, 1, granted, &[]),
            set_access(21, 10, 2, NoteAccess::Public, &[20]),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(notes[0].policy, Some(NoteAccess::Public));
        assert_eq!(notes[0].policy_heads, vec![hash(21)]);
        // But a *write* grant in the parent state is not admin: author 3,
        // granted Write by event 20's replacement, cannot re-scope.
        let events = vec![
            create(10, b"first"),
            set_access(
                20,
                10,
                1,
                NoteAccess::Scoped(vec![grant(3, NoteRole::Write)]),
                &[],
            ),
            set_access(21, 10, 3, NoteAccess::Public, &[20]),
        ];
        assert_eq!(
            fold_notes(&events),
            Err(NoteFoldError::UnauthorizedPolicy {
                event: hash(21),
                note: hash(10),
                author: author(3),
            })
        );
    }

    #[test]
    fn test_concurrent_policy_heads_fold_to_the_restrictive_merge() {
        // Two admins fork the policy chain from the same parent state: the
        // owner's event grants author 2 Admin, then owner and author 2 set
        // policy concurrently from that head.
        let base = NoteAccess::Scoped(vec![grant(2, NoteRole::Admin)]);
        let head_a = NoteAccess::Scoped(vec![grant(2, NoteRole::Write), grant(3, NoteRole::Read)]);
        let head_b = NoteAccess::Scoped(vec![grant(2, NoteRole::Read), grant(4, NoteRole::Admin)]);
        let events = vec![
            create(10, b"first"),
            set_access(20, 10, 1, base, &[]),
            set_access(21, 10, 1, head_a, &[20]),
            set_access(22, 10, 2, head_b, &[20]),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(notes[0].policy_heads, vec![hash(21), hash(22)]);
        // Per principal, the minimum role any granting head grants: author 2
        // drops to Read, author 3 keeps Read, author 4 keeps Admin.
        assert_eq!(
            notes[0].policy,
            Some(NoteAccess::Scoped(vec![
                grant(2, NoteRole::Read),
                grant(3, NoteRole::Read),
                grant(4, NoteRole::Admin),
            ]))
        );
        // The fold is the same whatever order the events arrive in.
        let mut reversed = events.clone();
        reversed.reverse();
        assert_eq!(fold_notes(&reversed).unwrap(), notes);
        // A public head merged with a scoped head stays scoped: a concurrent
        // loosening never takes effect while a tightening head stands.
        let events = vec![
            create(10, b"first"),
            set_access(20, 10, 1, NoteAccess::Public, &[]),
            set_access(
                21,
                10,
                1,
                NoteAccess::Scoped(vec![grant(3, NoteRole::Read)]),
                &[],
            ),
        ];
        // Both events build on the create (empty parents): two heads.
        let notes = fold_notes(&events).unwrap();
        assert_eq!(
            notes[0].policy,
            Some(NoteAccess::Scoped(vec![grant(3, NoteRole::Read)]))
        );
    }

    #[test]
    fn test_an_explicit_join_restores_a_single_policy_head() {
        let events = vec![
            create(10, b"first"),
            set_access(
                20,
                10,
                1,
                NoteAccess::Scoped(vec![grant(2, NoteRole::Admin)]),
                &[],
            ),
            set_access(
                21,
                10,
                1,
                NoteAccess::Scoped(vec![grant(3, NoteRole::Read)]),
                &[20],
            ),
            set_access(
                22,
                10,
                2,
                NoteAccess::Scoped(vec![grant(4, NoteRole::Read)]),
                &[20],
            ),
            // The join names both heads: its stated policy is the policy,
            // exactly — no merge residue.
            set_access(23, 10, 1, NoteAccess::Public, &[21, 22]),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(notes[0].policy_heads, vec![hash(23)]);
        assert_eq!(notes[0].policy, Some(NoteAccess::Public));
    }

    #[test]
    fn test_policy_event_parent_rules_are_fold_errors() {
        // A policy event for a note that was never created.
        assert_eq!(
            fold_notes(&[set_access(20, 99, 1, NoteAccess::Public, &[])]),
            Err(NoteFoldError::UnknownNote {
                revision: hash(20),
                note: hash(99),
            })
        );
        // A policy event naming an unknown parent.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                set_access(20, 10, 1, NoteAccess::Public, &[77]),
            ]),
            Err(NoteFoldError::UnknownParent {
                revision: hash(20),
                parent: hash(77),
            })
        );
        // A policy event naming a revision as its parent: policy parents are
        // the policy chain's own events.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                revise(11, 10, b"b", &[10]),
                set_access(20, 10, 1, NoteAccess::Public, &[11]),
            ]),
            Err(NoteFoldError::PolicyParentNotPolicy {
                event: hash(20),
                parent: hash(11),
                note: hash(10),
            })
        );
        // A policy chain cycle.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                set_access(20, 10, 1, NoteAccess::Public, &[21]),
                set_access(21, 10, 1, NoteAccess::Public, &[20]),
            ]),
            Err(NoteFoldError::CyclicParent {
                revision: hash(20),
                parent: hash(21),
            })
        );
    }

    #[test]
    fn test_policy_operations_are_checked_against_their_kind() {
        let access = NoteAccess::Public;
        // No parents is the first policy event: lawful.
        assert!(
            check_note_op(
                SET_ACCESS_KIND,
                &NoteOp::SetAccess {
                    note: hash(1),
                    access: access.clone(),
                    parents: Vec::new(),
                },
            )
            .is_ok()
        );
        // A parent twice, and too many parents.
        for parents in [
            vec![hash(1), hash(1)],
            (0..=MAX_PARENTS)
                .map(|n| hash(u8::try_from(n % 251).unwrap()))
                .collect(),
        ] {
            assert!(matches!(
                check_note_op(
                    SET_ACCESS_KIND,
                    &NoteOp::SetAccess {
                        note: hash(1),
                        access: access.clone(),
                        parents,
                    },
                ),
                Err(NoteError::Field(_))
            ));
        }
        // The wrong kind for the operation, and the reverse.
        assert!(matches!(
            check_note_op(
                REVISE_KIND,
                &NoteOp::SetAccess {
                    note: hash(1),
                    access: access.clone(),
                    parents: Vec::new(),
                },
            ),
            Err(NoteError::KindMismatch { .. })
        ));
        assert!(matches!(
            check_note_op(
                SET_ACCESS_KIND,
                &NoteOp::Create {
                    content: content(b"x")
                }
            ),
            Err(NoteError::KindMismatch { .. })
        ));
        assert!(is_note_kind(SET_ACCESS_KIND));
    }

    #[test]
    fn test_the_policy_event_id_is_a_function_of_the_transition() {
        let access = NoteAccess::Scoped(vec![grant(2, NoteRole::Read)]);
        let first = mint_policy_event_id(hash(10), author(1), &[], &access);
        assert_eq!(
            first,
            mint_policy_event_id(hash(10), author(1), &[], &access)
        );
        // Any change to the transition — signer, parents, policy — changes
        // the ID, so two different transitions never collide on one ID.
        assert_ne!(
            first,
            mint_policy_event_id(hash(10), author(2), &[], &access)
        );
        assert_ne!(
            first,
            mint_policy_event_id(hash(10), author(1), &[first], &access)
        );
        assert_ne!(
            first,
            mint_policy_event_id(hash(10), author(1), &[], &NoteAccess::Public)
        );
    }

    #[test]
    fn test_the_fold_reports_cycles_separately_from_unknown_parents() {
        for (events, revision, parent) in [
            (
                vec![create(10, b"a"), revise(11, 10, b"self", &[11])],
                11,
                11,
            ),
            (
                vec![
                    create(10, b"a"),
                    revise(11, 10, b"first", &[12]),
                    revise(12, 10, b"second", &[11]),
                ],
                11,
                12,
            ),
            (
                vec![
                    create(10, b"a"),
                    revise(11, 10, b"first", &[12]),
                    revise(12, 10, b"second", &[13]),
                    revise(13, 10, b"third", &[11]),
                ],
                11,
                12,
            ),
        ] {
            assert_eq!(
                fold_notes(&events),
                Err(NoteFoldError::CyclicParent {
                    revision: hash(revision),
                    parent: hash(parent),
                })
            );
        }
    }

    #[test]
    fn note_grant_and_applied_note_reject_unknown_fields() {
        let grant = NoteGrant {
            principal: NotePrincipal::User(author(1)),
            role: NoteRole::Write,
        };
        let mut grant_val = serde_json::to_value(&grant).expect("serialize NoteGrant");
        assert_eq!(
            serde_json::from_value::<NoteGrant>(grant_val.clone()).expect("roundtrip NoteGrant"),
            grant
        );
        grant_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<NoteGrant>(grant_val)
            .expect_err("NoteGrant must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );

        let applied = create(10, b"first");
        let mut applied_val = serde_json::to_value(&applied).expect("serialize AppliedNote");
        assert_eq!(
            serde_json::from_value::<AppliedNote>(applied_val.clone())
                .expect("roundtrip AppliedNote"),
            applied
        );
        applied_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<AppliedNote>(applied_val)
            .expect_err("AppliedNote must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }
}
