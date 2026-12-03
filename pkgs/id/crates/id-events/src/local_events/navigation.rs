//! Note links and native graph navigation over this node's event store (#7612 slice 3,
//! record on #5831).
//!
//! Slice 1 built the note subgraph projection ([`project_note_subgraph`]) over notes, a
//! link projection and a receipt-time resolver supplied by the caller. Slice 2 made the
//! event store record each event's first durable receipt time. This module binds the two
//! to the live store, so the navigation API runs over what the node actually holds:
//!
//! - [`LocalEvents::link_note`] signs a `note.link` event: one reference from a head
//!   revision of a source note to a target note, optionally pinned to one target revision.
//!   Before anything is signed it checks what the link projection would otherwise refuse
//!   on read, so a local write cannot break this store's projection.
//! - [`LocalEvents::note_links`] reads every applied `note.link` event back.
//! - [`LocalEvents::note_navigation`] projects the note subgraph as this node may see it,
//!   with the talk-page threads (#5834) on its readable notes: a top-level post is a
//!   `post` that `mentions` its note, a reply is a `reply` its root post `contains`, and
//!   each is `authored-by` its signer ([`id_store::note_navigation`] has the mapping). A
//!   talk post is on the graph only when it is on the note's talk page as this node reads
//!   it, so a note whose talk page this node cannot see contributes no thread.
//!
//! Order. A node and an edge sort by the first receipt time of the event that made them
//! (decision on #7612, comment 7260915351). Events stored before receipts were recorded are
//! the legacy cohort: they take [`LEGACY_RECEIPT`], so they sort after every timestamped
//! event and by ID among themselves, the order [`crate::event_store::FirstReceipts`] gives
//! them.
//!
//! Visibility. A note enters the graph only when this node's key may read it under the
//! #5678 read order with no owner or server default configured here: the note's recorded
//! policy, else public. The note's owner is the key that signed its `note.create`. A group
//! grant admits this node when its key is on the group's roster in this store. Everything
//! else is dropped before projection, so no node, edge or link surface of an unreadable
//! note reaches a caller (#5831 decision 7).
//!
//! A link this store cannot project is skipped rather than failing the whole graph: one
//! whose source or target note, asserting revision or pinned revision is not held here. A
//! sync peer can deliver such a link before its notes, and it is not navigable until they
//! arrive.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use anyhow::{Context, Result, bail};
use p2panda_core::Hash;

use super::LocalEvents;
use id_core::graph::navigation::NavGraph;
use id_core::waiting::AuthorKey;
use id_store::chain::{ChainExt, sign};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NotePrincipal, NoteRole};
use id_store::note_links::{AppliedLink, LINK_KIND, NoteLinkOp, check_note_link_op, project_links};
use id_store::note_navigation::project_navigation_subgraph;
use id_store::notes::NoteRecord;
use id_store::read_authority::{ReadDefaults, resolve_read, role_for};

/// The receipt time the navigation graph gives an event with no recorded first receipt
/// (the legacy cohort): it sorts after every timestamped event, by ID among its cohort.
pub const LEGACY_RECEIPT: u64 = u64::MAX;

impl LocalEvents {
    /// Signs a `note.link` event: a reference from `revision`, a head revision of the
    /// note `source`, to the note `target`, as the author wrote it (`surface`), pinned to
    /// the target revision `pin` when one is given. The new event's ID is returned.
    ///
    /// # Errors
    ///
    /// Fails if `source` or `target` is not a note in this store, `revision` is not a
    /// current head of `source`, `pin` is not a revision of `target`, the operation breaks
    /// a link rule (such as the surface's length), or the store cannot record the event.
    pub fn link_note(
        &mut self,
        source: Hash,
        revision: Hash,
        target: Hash,
        surface: &str,
        pin: Option<Hash>,
    ) -> Result<Hash> {
        let source_note = self.note_history(source)?;
        let target_note = self.note_history(target)?;
        let Some(asserting) = source_note.revision(revision) else {
            bail!(
                "{} is not a revision of note {}",
                revision.to_hex(),
                source.to_hex()
            );
        };
        if !source_note.heads.contains(&revision) {
            bail!(
                "{} is not a current head of note {}, so its link would never be projected",
                revision.to_hex(),
                source.to_hex()
            );
        }
        let mut authors: HashSet<AuthorKey> = HashSet::from([asserting.author]);
        authors.extend(owner_of(&target_note));
        if let Some(pin) = pin {
            let Some(pinned) = target_note.revision(pin) else {
                bail!(
                    "{} is not a revision of note {}",
                    pin.to_hex(),
                    target.to_hex()
                );
            };
            authors.insert(pinned.author);
        }
        let op = NoteLinkOp::Assert {
            source,
            revision,
            target,
            surface: surface.to_owned(),
            pin,
        };
        check_note_link_op(LINK_KIND, &op)?;
        // Reserve the current heads of every author the link depends on in `after`, as a
        // revision does for its parents' authors, so a receiver past the frontier cap
        // cannot apply the link before the notes it names.
        let required: Vec<Hash> = self
            .frontier()?
            .into_iter()
            .filter(|head| authors.contains(&head.author))
            .map(|head| head.event)
            .collect();
        let author = self.author();
        let after = self.bounded_after(&required)?;
        let chain = self
            .read_store(|store| store.chain(&author))?
            .unwrap_or_default();
        let ext = ChainExt {
            kind: LINK_KIND.to_owned(),
            group: None,
            after,
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: Some(op),
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        let event = sign(&self.key, chain.next_seq, chain.head, None, ext)?;
        self.admit_local_event(&event, None)
    }

    /// Every applied `note.link` event in the store, in event ID order.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read.
    pub fn note_links(&self) -> Result<Vec<AppliedLink>> {
        let mut links = self.read_store(|store| {
            let mut found = Vec::new();
            for (author, _) in store.chains()? {
                for event in store.applied_events(&author, None, None, usize::MAX)? {
                    let ext = &event.header.extensions;
                    if ext.kind != LINK_KIND {
                        continue;
                    }
                    if let Some(op) = &ext.link {
                        found.push(AppliedLink {
                            id: event.id,
                            author: *event.header.verifying_key.as_bytes(),
                            op: op.clone(),
                        });
                    }
                }
            }
            Ok(found)
        })?;
        links.sort_by_key(|link| link.id);
        links.dedup_by_key(|link| link.id);
        Ok(links)
    }

    /// The note subgraph of the navigation API as this node may see it: its readable
    /// notes, their versions and authors, the references between them and the talk-page
    /// threads on them, ordered by first receipt time (see the module documentation).
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read, its notes do not fold, or the projection
    /// refuses a relation.
    pub fn note_navigation(&self) -> Result<NavGraph> {
        let notes = self.notes()?;
        let links = navigable_links(&notes, self.note_links()?);
        let projection = project_links(&notes, &links).context("projecting note links")?;

        let mut ids: Vec<Hash> = Vec::new();
        for note in &notes {
            ids.push(note.id);
            ids.extend(note.revisions.iter().map(|revision| revision.id));
        }
        ids.extend(links.iter().map(|link| link.id));
        let readable = self.readable_notes(&notes)?;
        let talk = self.talk_posts_on_notes(&readable)?;
        ids.extend(talk.iter().map(|post| post.event));
        let receipts = self.read_store(|store| store.first_receipts(&ids))?;
        let receipt_at = |id: &Hash| Some(receipts.get(id).unwrap_or(LEGACY_RECEIPT));

        let can_read = |id: &Hash| readable.contains(id);
        project_navigation_subgraph(&notes, &projection, &talk, &receipt_at, &can_read)
            .context("projecting the note navigation graph")
    }

    /// The IDs of the notes this node's key may read (see the module documentation).
    fn readable_notes(&self, notes: &[NoteRecord]) -> Result<BTreeSet<Hash>> {
        let named_groups: BTreeSet<Hash> = notes
            .iter()
            .filter_map(|note| match &note.policy {
                Some(NoteAccess::Scoped(grants)) => Some(grants),
                _ => None,
            })
            .flatten()
            .filter_map(|grant| match grant.principal {
                NotePrincipal::Group(group) => Some(group),
                NotePrincipal::User(_) => None,
            })
            .collect();
        let mut rosters: BTreeMap<Hash, BTreeSet<AuthorKey>> = BTreeMap::new();
        for group in named_groups {
            let roster = self.read_store(|store| store.roster(&group))?;
            rosters.insert(group, roster.into_iter().collect());
        }
        // A roster member reads under a group grant; the grant's own role caps it.
        let groups = GroupRoles::new(move |group, member| {
            rosters
                .get(&group)
                .filter(|roster| roster.contains(&member))
                .map(|_| NoteRole::Read)
        });

        let reader = self.author();
        let defaults = ReadDefaults::none();
        Ok(notes
            .iter()
            .filter(|note| {
                owner_of(note).is_some_and(|owner| {
                    let resolved = resolve_read(note.policy.as_ref(), &defaults);
                    role_for(owner, &resolved.access, reader, &groups).is_some()
                })
            })
            .map(|note| note.id)
            .collect())
    }
}

/// The key that signed the note's `note.create`, which owns the note.
fn owner_of(note: &NoteRecord) -> Option<AuthorKey> {
    note.revision(note.id).map(|create| create.author)
}

/// The links [`project_links`] can project over `notes`: each names a held source note,
/// a revision of it, a held target note and, when pinned, a revision of the target.
fn navigable_links(notes: &[NoteRecord], links: Vec<AppliedLink>) -> Vec<AppliedLink> {
    let by_id: BTreeMap<Hash, &NoteRecord> = notes.iter().map(|note| (note.id, note)).collect();
    links
        .into_iter()
        .filter(|link| {
            let NoteLinkOp::Assert {
                source,
                revision,
                target,
                pin,
                ..
            } = &link.op;
            let (Some(source), Some(target)) = (by_id.get(source), by_id.get(target)) else {
                return false;
            };
            source.revision(*revision).is_some()
                && pin.is_none_or(|pin| target.revision(pin).is_some())
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    //! Oracle: the #5831 decision record (decisions 1, 4, 6 and 7) and the receipt-time
    //! decision on #7612. The graph holds typed note relations only, orders them by first
    //! receipt, and never shows a note this node may not read.

    use id_core::graph::navigation::{
        Bounds, NodeId, NodeKind, Request, backlinks, threads_for_object,
    };
    use id_store::note_checkpoints::NoteGrant;
    use id_store::notes::{NoteOp, SET_ACCESS_KIND};
    use p2panda_core::SigningKey;

    use super::*;
    use crate::event_store::Ingest;

    fn node(byte: u8) -> (tempfile::TempDir, LocalEvents) {
        let dir = tempfile::tempdir().unwrap();
        let events = LocalEvents::open(dir.path(), SigningKey::from_bytes(&[byte; 32])).unwrap();
        (dir, events)
    }

    fn note_node(hash: Hash) -> NodeId {
        NodeId::new(hash.to_hex())
    }

    /// Moves every applied event `from` signed into `to`'s store, as a sync session would.
    fn sync(from: &LocalEvents, to: &LocalEvents) {
        let events = from
            .read_store(|store| store.applied_events(&from.author(), None, None, usize::MAX))
            .unwrap();
        for event in &events {
            let ingested = to.store.ingest(&event.bytes, None, 0).unwrap();
            assert!(matches!(ingested, Ingest::Accepted { .. }), "{ingested:?}");
        }
    }

    /// Records a policy on `note`, signed by this node, scoping it to `grants`.
    fn scope(events: &mut LocalEvents, note: Hash, grants: Vec<NoteGrant>) {
        events
            .record(
                SET_ACCESS_KIND,
                None,
                None,
                None,
                None,
                Some(NoteOp::SetAccess {
                    note,
                    access: NoteAccess::Scoped(grants),
                    parents: Vec::new(),
                }),
                None,
                None,
                &[],
            )
            .unwrap();
    }

    #[test]
    fn a_signed_link_is_read_back_and_navigated_as_a_reference() {
        let (_dir, mut events) = node(1);
        let source = events.create_note("text/markdown", b"source").unwrap();
        let target = events.create_note("text/markdown", b"target").unwrap();
        let link = events
            .link_note(source, source, target, "[[target]]", None)
            .unwrap();

        let links = events.note_links().unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].id, link);
        assert_eq!(links[0].author, events.author());

        let graph = events.note_navigation().unwrap();
        let request = Request::new(note_node(target), 50);
        let page = backlinks(&graph, &request, &|_| true, &Bounds::default()).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].node.id, note_node(source));
    }

    #[test]
    fn every_node_and_edge_takes_its_first_receipt_time() {
        let (_dir, mut events) = node(2);
        let source = events.create_note("text/markdown", b"source").unwrap();
        let target = events.create_note("text/markdown", b"target").unwrap();
        events
            .link_note(source, source, target, "target", None)
            .unwrap();
        let graph = events.note_navigation().unwrap();
        let note = graph.node(&note_node(source)).unwrap();
        assert_eq!(note.kind, NodeKind::Note);
        let recorded = events
            .read_store(|store| store.first_receipt(&source))
            .unwrap()
            .unwrap();
        assert_eq!(note.created_at, recorded);
        assert_ne!(note.created_at, LEGACY_RECEIPT);
    }

    #[test]
    fn a_link_is_refused_from_a_superseded_revision_or_to_a_foreign_pin() {
        let (_dir, mut events) = node(3);
        let source = events.create_note("text/markdown", b"one").unwrap();
        let target = events.create_note("text/markdown", b"target").unwrap();
        events
            .revise_note(source, "text/markdown", b"two", &[source])
            .unwrap();
        let superseded = events.link_note(source, source, target, "target", None);
        assert!(superseded.is_err(), "{superseded:?}");
        let foreign_pin = events.link_note(source, source, target, "target", Some(source));
        assert!(foreign_pin.is_err(), "{foreign_pin:?}");
        let missing = events.link_note(source, source, Hash::from_bytes([9; 32]), "x", None);
        assert!(missing.is_err(), "{missing:?}");
        assert_eq!(events.note_links().unwrap(), Vec::<AppliedLink>::new());
    }

    #[test]
    fn a_note_this_node_may_not_read_never_enters_the_graph() {
        let (_owner_dir, mut owner) = node(4);
        let (_reader_dir, reader) = node(5);
        let public = owner.create_note("text/markdown", b"public").unwrap();
        let private = owner.create_note("text/markdown", b"private").unwrap();
        let granted = owner.create_note("text/markdown", b"granted").unwrap();
        scope(&mut owner, private, Vec::new());
        scope(
            &mut owner,
            granted,
            vec![NoteGrant {
                principal: NotePrincipal::User(reader.author()),
                role: NoteRole::Read,
            }],
        );
        owner
            .link_note(private, private, public, "public", None)
            .unwrap();
        sync(&owner, &reader);

        // The owner reads all three, and its own link.
        let owners = owner.note_navigation().unwrap();
        assert!(owners.node(&note_node(private)).is_some());
        let request = Request::new(note_node(public), 50);
        let page = backlinks(&owners, &request, &|_| true, &Bounds::default()).unwrap();
        assert_eq!(page.items.len(), 1);

        // The reader sees the public and granted notes; the private note and the link it
        // asserts are gone without a trace.
        let readers = reader.note_navigation().unwrap();
        assert!(readers.node(&note_node(public)).is_some());
        assert!(readers.node(&note_node(granted)).is_some());
        assert!(readers.node(&note_node(private)).is_none());
        let page = backlinks(&readers, &request, &|_| true, &Bounds::default()).unwrap();
        assert_eq!(page.items, Vec::new());
        let neighbors = Request::new(note_node(public), 50);
        let page = id_core::graph::navigation::neighbors(
            &readers,
            &neighbors,
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert!(
            page.items
                .iter()
                .all(|step| step.node.id != note_node(private))
        );
    }

    #[test]
    fn a_link_whose_notes_have_not_arrived_is_skipped_not_fatal() {
        let (_author_dir, mut author) = node(6);
        let (_peer_dir, peer) = node(7);
        let source = author.create_note("text/markdown", b"source").unwrap();
        let target = author.create_note("text/markdown", b"target").unwrap();
        author
            .link_note(source, source, target, "target", None)
            .unwrap();
        let link = author.note_links().unwrap()[0].clone();
        let notes = author.notes().unwrap();
        let held: Vec<NoteRecord> = notes.into_iter().filter(|n| n.id == source).collect();
        assert_eq!(
            navigable_links(&held, vec![link.clone()]),
            Vec::<AppliedLink>::new()
        );
        assert_eq!(
            navigable_links(&author.notes().unwrap(), vec![link]).len(),
            1
        );
        // A peer holding nothing still projects an empty graph.
        assert_eq!(peer.note_navigation().unwrap().node_count(), 0);
    }

    #[test]
    fn a_notes_talk_page_threads_are_its_navigation_threads() {
        let (_dir, mut events) = node(6);
        let note = events.create_note("text/markdown", b"discussed").unwrap();
        let other = events.create_note("text/markdown", b"quiet").unwrap();
        let first = events.post_talk(note, None, None, "first thread").unwrap();
        let reply = events
            .post_talk(note, Some(first.post_id), None, "a reply")
            .unwrap();
        let nested = events
            .post_talk(note, Some(reply.post_id), None, "a reply to the reply")
            .unwrap();
        let second = events.post_talk(note, None, None, "second thread").unwrap();
        let talk_node =
            |post: &crate::local_events::TalkEntry| NodeId::new(format!("talk:{}", post.post_id));

        let graph = events.note_navigation().unwrap();
        // Oracle: #5831 threads-for-object, over the live store. The note's threads are
        // its top-level talk posts, in first-receipt order; the quiet note has none.
        let page = threads_for_object(
            &graph,
            &Request::new(note_node(note), 50),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        let roots: Vec<NodeId> = page.items.iter().map(|node| node.id.clone()).collect();
        // Two posts can share a millisecond, so the expected order is (created_at, id).
        let mut expected = vec![talk_node(&first), talk_node(&second)];
        expected.sort_by_key(|id| (graph.node(id).unwrap().created_at, id.0.clone()));
        assert_eq!(roots, expected);
        assert_eq!(graph.node(&talk_node(&first)).unwrap().kind, NodeKind::Post);
        assert_eq!(
            graph.node(&talk_node(&nested)).unwrap().kind,
            NodeKind::Reply
        );
        let page = threads_for_object(
            &graph,
            &Request::new(talk_node(&nested), 50),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(page.items[0].id, talk_node(&first));
        let page = threads_for_object(
            &graph,
            &Request::new(note_node(other), 50),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(page.items, Vec::new());

        // Each post takes the first receipt time of the event that carries it.
        let recorded = events
            .read_store(|store| store.first_receipt(&reply.event))
            .unwrap()
            .unwrap();
        assert_eq!(graph.node(&talk_node(&reply)).unwrap().created_at, recorded);
    }
}
