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

/// The kind of a `note.set_access` event, which names its note, the access policy it
/// states, and the policy events it supersedes in its header (#16717).
pub const SET_ACCESS_KIND: &str = "note.set_access";

/// The most parent revisions one `note.revise` may name. A merge of more heads than this is
/// several merges.
pub const MAX_PARENTS: usize = 32;

/// What a principal may do with a note, least to most (#2048 Q3's
/// own ladder for notes: read, write, admin). This is the note
/// layer's vocabulary, deliberately separate from the group layer's
/// wider `Role`: a group resolver maps its roles onto these three
/// (Read -> Read, Write/Manage -> Write, Admin -> Admin) when it
/// answers for a group grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NoteRole {
    /// May read the note's content.
    Read,
    /// May append revisions to the note.
    Write,
    /// May append, and may change the note's access policy.
    Admin,
}

/// Who a grant names: one account key, or a group (whose members'
/// roles a group resolver answers for).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotePrincipal {
    /// A single account, by its key.
    User(AuthorKey),
    /// A group, by its ID.
    Group(Hash),
}

/// One access grant on a note: a principal and what it may do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteGrant {
    /// Who the grant names.
    pub principal: NotePrincipal,
    /// What the named principal may do.
    pub role: NoteRole,
}

/// A note's access policy (#2048 Q3, ledger shared-notes-read-3819:
/// notes are public by default, or read/write/admin to one or more
/// groups and users).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteAccess {
    /// Public by default: anyone may read the note, and anyone may
    /// append a revision — appends are signed, so a public append
    /// is still an attributed revision, never a silent overwrite
    /// (#2048 Q2).
    #[default]
    Public,
    /// Scoped: only the listed grants (and the note's owner, who is
    /// always Admin) hold any access. An author with no grant at or
    /// above the needed role is refused.
    Scoped(Vec<NoteGrant>),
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
    /// States a note's access policy, replacing the policy its parents state
    /// (#16717): policies replicate with the note log as signed events, folded
    /// by [`fold_notes`] with the fold-time authority rule — the author must
    /// have held Admin under the policy state the named parents produce.
    SetAccess {
        /// The note's stable ID: the ID of its `note.create` event.
        note: Hash,
        /// The full replacement policy (the same value the checkpoint core's
        /// `set_access` takes: replace, not patch).
        access: NoteAccess,
        /// The policy events this one supersedes: empty for a note's first
        /// policy event (which builds on the create), else the current policy
        /// head(s) — the causal-parent discipline revisions apply, applied to
        /// the policy chain. Naming every current head joins them and
        /// restores a single head with exactly this event's policy.
        parents: Vec<Hash>,
    },
}

impl NoteOp {
    /// The content the operation names, when it names any: a policy
    /// operation names no content.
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
/// revision names no parents, more than [`MAX_PARENTS`] parents, or a parent twice.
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
            // A policy event names the policy events it supersedes:
            // none for a note's first (it builds on the create), else
            // the current policy heads. The count and duplication
            // rules are the revision rules; emptiness differs — a
            // first policy event is exactly the empty case.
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
    /// The note's access policy as its policy events fold to it (#16717):
    /// `None` when the log holds no `note.set_access` event for the note —
    /// "no policy in the events" is a distinct state from any stated
    /// policy, and the checkpoint layer falls it through to a seeded
    /// policy, then the public default. With several policy heads this
    /// is their restrictive merge (see [`restrictive_merge`]).
    pub policy: Option<NoteAccess>,
    /// The note's policy heads, in ID order: the policy events no other
    /// policy event names as a parent. Empty exactly when `policy` is
    /// `None`. A new policy event names these as its parents.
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
    /// A policy event names a note with no applied create event.
    #[error("policy event {event} names note {note}, which has no create event")]
    UnknownPolicyNote {
        /// The policy event that names the missing note.
        event: Hash,
        /// The note it names.
        note: Hash,
    },
    /// A policy event names a parent that is not any note event in the fold.
    #[error("policy event {event} names parent {parent}, which is not a note event")]
    UnknownPolicyParent {
        /// The policy event that names the missing parent.
        event: Hash,
        /// The parent it names.
        parent: Hash,
    },
    /// A policy event names a parent that is not a policy event of the same
    /// note (a revision, a create, or another note's policy event).
    #[error("policy event {event} names parent {parent}, which is not a policy event of note {note}")]
    ForeignPolicyParent {
        /// The policy event that names the foreign parent.
        event: Hash,
        /// The parent it names.
        parent: Hash,
        /// The note the policy event belongs to.
        note: Hash,
    },
    /// A policy event's author did not hold Admin under the policy state
    /// its named parents produce, so the event is a forgery against the
    /// policy chain and the fold refuses the whole set: policy state is
    /// security state, and silently skipping a forged policy event would
    /// also silently skip a genuine one delivered in the same batch
    /// (#16717 §3).
    #[error("policy event {event} is signed by {author:?}, who held no Admin grant under its parent policy state")]
    UnauthorizedPolicy {
        /// The policy event that failed the authority check.
        event: Hash,
        /// The key that signed it.
        author: AuthorKey,
    },
    /// A policy graph contains a cycle, so its events cannot be folded causally.
    #[error("policy event {event} names parent {parent} in a cycle")]
    CyclicPolicyParent {
        /// A policy event in the cycle.
        event: Hash,
        /// The present, same-note policy event it is waiting on.
        parent: Hash,
    },
}

/// The restrictive merge of concurrent policy heads' stated policies
/// (#16717 §3): [`NoteAccess::Public`] only when every head is public;
/// otherwise [`NoteAccess::Scoped`] carrying, per principal named by
/// any scoped head, the minimum role any head grants them — a public
/// head counts as granting every named principal [`NoteRole::Write`],
/// and a head that does not grant a principal does not vote on it.
/// A concurrent loosening therefore never takes effect while a
/// stricter head stands, and a concurrent tightening is never lost.
/// The merge reads only the head set, never an order, so every peer
/// folding the same events computes the same policy; the grants come
/// out in principal order so the merged value is canonical.
#[must_use]
pub fn restrictive_merge(heads: &[NoteAccess]) -> NoteAccess {
    if heads.iter().all(|head| matches!(head, NoteAccess::Public)) {
        return NoteAccess::Public;
    }
    let mut grants: Vec<NoteGrant> = Vec::new();
    for head in heads {
        let NoteAccess::Scoped(head_grants) = head else {
            continue;
        };
        for grant in head_grants {
            match grants
                .iter_mut()
                .find(|existing| existing.principal == grant.principal)
            {
                Some(existing) => existing.role = existing.role.min(grant.role),
                None => grants.push(grant.clone()),
            }
        }
    }
    if heads.iter().any(|head| matches!(head, NoteAccess::Public)) {
        for grant in &mut grants {
            grant.role = grant.role.min(NoteRole::Write);
        }
    }
    grants.sort_by_key(|grant| match grant.principal {
        NotePrincipal::User(key) => (0, key),
        NotePrincipal::Group(id) => (1, *id.as_bytes()),
    });
    NoteAccess::Scoped(grants)
}

/// Whether `author` held Admin under a stated parent policy state, as
/// the fold judges it (#16717 §3): the owner always qualifies; anyone
/// else needs a direct Admin grant in the parent state. Group grants
/// confer no fold-time authority — membership is a resolver's answer,
/// not log state — and a public state grants no Admin. `None` is the
/// base state before any policy event: owner only.
fn holds_admin(owner: AuthorKey, parent_state: Option<&NoteAccess>, author: AuthorKey) -> bool {
    if author == owner {
        return true;
    }
    match parent_state {
        Some(NoteAccess::Scoped(grants)) => grants.iter().any(|grant| {
            grant.principal == NotePrincipal::User(author) && grant.role == NoteRole::Admin
        }),
        _ => false,
    }
}

/// Folds applied note events into one record per note, in note ID order.
///
/// A revision is folded only once every parent it names is folded, so the result does not
/// depend on the order `events` are given in. Revisions and heads are in ID order.
///
/// # Errors
///
/// Returns [`NoteFoldError`] when two events share an ID, a revision names a note with no
/// create event in the set, or a revision names a parent that is unknown or belongs to
/// another note. Returns [`NoteFoldError::CyclicParent`] when revisions form a cycle.
/// The policy errors mirror these for `note.set_access` events, plus
/// [`NoteFoldError::UnauthorizedPolicy`] when a policy event's author held no Admin
/// under its parent policy state.
pub fn fold_notes(events: &[AppliedNote]) -> Result<Vec<NoteRecord>, NoteFoldError> {
    let mut by_id: HashMap<Hash, &AppliedNote> = HashMap::with_capacity(events.len());
    for event in events {
        if by_id.insert(event.id, event).is_some() {
            return Err(NoteFoldError::DuplicateEvent(event.id));
        }
    }
    // The note each revise event belongs to, by the revise event's ID. A create belongs to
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
        // The note's policy events fold under their own causal
        // discipline (#16717 §3): an event folds once its parents
        // have, and only when its author held Admin under the policy
        // state its parents produce — the state a parent set states
        // is the restrictive merge over the parents' own stated
        // policies, since parents are heads of their ancestor graph.
        let mut policy_pending: Vec<&AppliedNote> = events
            .iter()
            .filter(|candidate| {
                matches!(&candidate.op, NoteOp::SetAccess { note, .. } if *note == note_id)
            })
            .collect();
        policy_pending.sort_by_key(|candidate| *candidate.id.as_bytes());
        let mut folded_policy: HashMap<Hash, &NoteAccess> = HashMap::new();
        while !policy_pending.is_empty() {
            let mut progressed = false;
            let mut rest: Vec<&AppliedNote> = Vec::with_capacity(policy_pending.len());
            for candidate in policy_pending {
                let NoteOp::SetAccess {
                    access, parents, ..
                } = &candidate.op
                else {
                    continue;
                };
                for parent in parents {
                    match by_id.get(parent).map(|parent_event| &parent_event.op) {
                        None => {
                            return Err(NoteFoldError::UnknownPolicyParent {
                                event: candidate.id,
                                parent: *parent,
                            });
                        }
                        Some(NoteOp::SetAccess { note, .. }) if *note == note_id => {}
                        Some(_) => {
                            return Err(NoteFoldError::ForeignPolicyParent {
                                event: candidate.id,
                                parent: *parent,
                                note: note_id,
                            });
                        }
                    }
                }
                if parents.iter().all(|parent| folded_policy.contains_key(parent)) {
                    let parent_state = if parents.is_empty() {
                        None
                    } else {
                        let stated: Vec<NoteAccess> = parents
                            .iter()
                            .map(|parent| folded_policy[parent].clone())
                            .collect();
                        Some(restrictive_merge(&stated))
                    };
                    if !holds_admin(event.author, parent_state.as_ref(), candidate.author) {
                        return Err(NoteFoldError::UnauthorizedPolicy {
                            event: candidate.id,
                            author: candidate.author,
                        });
                    }
                    folded_policy.insert(candidate.id, access);
                    progressed = true;
                } else {
                    rest.push(candidate);
                }
            }
            if !progressed {
                // Every remaining policy event waits on a parent this
                // note's policy fold never produces: a cycle.
                let stuck = rest[0];
                let NoteOp::SetAccess { parents, .. } = &stuck.op else {
                    unreachable!("policy pending holds only set-access events");
                };
                let parent = parents
                    .iter()
                    .find(|parent| !folded_policy.contains_key(parent))
                    .copied()
                    .unwrap_or(stuck.id);
                return Err(NoteFoldError::CyclicPolicyParent {
                    event: stuck.id,
                    parent,
                });
            }
            policy_pending = rest;
        }
        let named_as_policy_parent: HashSet<Hash> = events
            .iter()
            .filter_map(|candidate| match &candidate.op {
                NoteOp::SetAccess { note, parents, .. } if *note == note_id => {
                    Some(parents.iter().copied())
                }
                _ => None,
            })
            .flatten()
            .collect();
        let mut policy_heads: Vec<Hash> = folded_policy
            .keys()
            .copied()
            .filter(|id| !named_as_policy_parent.contains(id))
            .collect();
        policy_heads.sort_by_key(|id| *id.as_bytes());
        let policy = if policy_heads.is_empty() {
            None
        } else {
            let stated: Vec<NoteAccess> = policy_heads
                .iter()
                .map(|head| folded_policy[head].clone())
                .collect();
            Some(restrictive_merge(&stated))
        };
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
        notes.push(NoteRecord {
            id: note_id,
            revisions,
            heads,
            policy,
            policy_heads,
        });
    }
    // A revise whose note has no create in the set was never visited above.
    for event in events {
        if let NoteOp::Revise { note, .. } = &event.op {
            if !matches!(
                by_id.get(note).map(|create| &create.op),
                Some(NoteOp::Create { .. })
            ) {
                return Err(NoteFoldError::UnknownNote {
                    revision: event.id,
                    note: *note,
                });
            }
        }
        if let NoteOp::SetAccess { note, .. } = &event.op {
            if !matches!(
                by_id.get(note).map(|create| &create.op),
                Some(NoteOp::Create { .. })
            ) {
                return Err(NoteFoldError::UnknownPolicyNote {
                    event: event.id,
                    note: *note,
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

    fn scoped(grants: Vec<NoteGrant>) -> NoteAccess {
        NoteAccess::Scoped(grants)
    }

    #[test]
    fn test_policy_events_fold_the_policy_and_its_heads() {
        // No policy events: no folded policy — a distinct state from
        // any stated policy.
        let plain = fold_notes(&[create(10, b"first")]).unwrap();
        assert_eq!(plain[0].policy, None);
        assert_eq!(plain[0].policy_heads, Vec::<Hash>::new());

        let events = vec![
            create(10, b"first"),
            set_access(20, 10, 1, scoped(vec![grant(2, NoteRole::Write)]), &[]),
            set_access(
                21,
                10,
                1,
                scoped(vec![grant(2, NoteRole::Read), grant(3, NoteRole::Admin)]),
                &[20],
            ),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(
            notes[0].policy,
            Some(scoped(vec![
                grant(2, NoteRole::Read),
                grant(3, NoteRole::Admin)
            ]))
        );
        assert_eq!(notes[0].policy_heads, vec![hash(21)]);
        // The fold is the same whatever order the events arrive in.
        let mut reversed = events.clone();
        reversed.reverse();
        assert_eq!(notes, fold_notes(&reversed).unwrap());
    }

    #[test]
    fn test_a_forged_policy_event_fails_the_fold() {
        // Oracle (#16717 §3): a policy event is valid only if its
        // author held Admin under its parent policy state; a forged
        // event fails the fold rather than being skipped.
        // A first policy event signed by anyone but the owner.
        let forged_first = vec![
            create(10, b"first"),
            set_access(20, 10, 2, scoped(vec![]), &[]),
        ];
        assert_eq!(
            fold_notes(&forged_first),
            Err(NoteFoldError::UnauthorizedPolicy {
                event: hash(20),
                author: author(2),
            })
        );
        // A later event signed by an author the parent state grants
        // only Write.
        let forged_later = vec![
            create(10, b"first"),
            set_access(20, 10, 1, scoped(vec![grant(2, NoteRole::Write)]), &[]),
            set_access(21, 10, 2, NoteAccess::Public, &[20]),
        ];
        assert_eq!(
            fold_notes(&forged_later),
            Err(NoteFoldError::UnauthorizedPolicy {
                event: hash(21),
                author: author(2),
            })
        );
        // The same shape signed by a granted Admin folds.
        let granted = vec![
            create(10, b"first"),
            set_access(20, 10, 1, scoped(vec![grant(2, NoteRole::Admin)]), &[]),
            set_access(21, 10, 2, NoteAccess::Public, &[20]),
        ];
        let notes = fold_notes(&granted).unwrap();
        assert_eq!(notes[0].policy, Some(NoteAccess::Public));
    }

    #[test]
    fn test_concurrent_policy_heads_fold_to_the_restrictive_merge() {
        // Oracle (#16717 §3): concurrent heads merge restrictively —
        // per principal, the minimum role any granting head states —
        // on every peer, whatever order the events arrived in.
        let base = set_access(
            20,
            10,
            1,
            scoped(vec![grant(2, NoteRole::Admin), grant(3, NoteRole::Write)]),
            &[],
        );
        let head_a = set_access(
            21,
            10,
            1,
            scoped(vec![
                grant(2, NoteRole::Admin),
                grant(3, NoteRole::Read),
                grant(4, NoteRole::Write),
            ]),
            &[20],
        );
        let head_b = set_access(
            22,
            10,
            2,
            scoped(vec![grant(2, NoteRole::Write), grant(5, NoteRole::Admin)]),
            &[20],
        );
        let events = vec![create(10, b"first"), base, head_a, head_b];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(notes[0].policy_heads, vec![hash(21), hash(22)]);
        assert_eq!(
            notes[0].policy,
            Some(scoped(vec![
                grant(2, NoteRole::Write),
                grant(3, NoteRole::Read),
                grant(4, NoteRole::Write),
                grant(5, NoteRole::Admin),
            ]))
        );
        let mut reversed = events.clone();
        reversed.reverse();
        assert_eq!(notes, fold_notes(&reversed).unwrap());

        // A public head never loosens a scoped one: the merge is
        // scoped, and the public head caps named grants at Write.
        let events = vec![
            create(10, b"first"),
            set_access(20, 10, 1, NoteAccess::Public, &[]),
            set_access(21, 10, 1, scoped(vec![grant(3, NoteRole::Admin)]), &[]),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(
            notes[0].policy,
            Some(scoped(vec![grant(3, NoteRole::Write)]))
        );
    }

    #[test]
    fn test_a_join_policy_event_restores_a_single_head() {
        // Oracle (#16717 §3): a policy event naming every current
        // head supersedes them all, with exactly its stated policy.
        let events = vec![
            create(10, b"first"),
            set_access(20, 10, 1, scoped(vec![grant(5, NoteRole::Admin)]), &[]),
            set_access(21, 10, 1, scoped(vec![grant(3, NoteRole::Read)]), &[]),
            set_access(22, 10, 5, NoteAccess::Public, &[20, 21]),
        ];
        let notes = fold_notes(&events).unwrap();
        assert_eq!(notes[0].policy_heads, vec![hash(22)]);
        assert_eq!(notes[0].policy, Some(NoteAccess::Public));
    }

    #[test]
    fn test_policy_parent_errors_are_named() {
        // A policy event for a note with no create.
        assert_eq!(
            fold_notes(&[set_access(20, 99, 1, NoteAccess::Public, &[])]),
            Err(NoteFoldError::UnknownPolicyNote {
                event: hash(20),
                note: hash(99),
            })
        );
        // A parent that is not a note event at all.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                set_access(20, 10, 1, NoteAccess::Public, &[77]),
            ]),
            Err(NoteFoldError::UnknownPolicyParent {
                event: hash(20),
                parent: hash(77),
            })
        );
        // A parent that is a revision of the note, not a policy event.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                revise(11, 10, b"b", &[10]),
                set_access(20, 10, 1, NoteAccess::Public, &[11]),
            ]),
            Err(NoteFoldError::ForeignPolicyParent {
                event: hash(20),
                parent: hash(11),
                note: hash(10),
            })
        );
        // A parent that is another note's policy event.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                create(30, b"b"),
                set_access(20, 30, 1, NoteAccess::Public, &[]),
                set_access(21, 10, 1, NoteAccess::Public, &[20]),
            ]),
            Err(NoteFoldError::ForeignPolicyParent {
                event: hash(21),
                parent: hash(20),
                note: hash(10),
            })
        );
        // Two policy events naming each other: a cycle, reported
        // apart from an unknown parent.
        assert_eq!(
            fold_notes(&[
                create(10, b"a"),
                set_access(20, 10, 1, NoteAccess::Public, &[21]),
                set_access(21, 10, 1, NoteAccess::Public, &[20]),
            ]),
            Err(NoteFoldError::CyclicPolicyParent {
                event: hash(20),
                parent: hash(21),
            })
        );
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
}
