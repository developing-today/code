//! The note/reference subgraph projection for native navigation (#7612).
//!
//! This is the first store-backed slice of the canonical graph in
//! `id_core::graph::navigation`: notes, their edit states and authors, and
//! the current note-link projection. The caller supplies the EventStore's
//! first-receipt time by event ID (decision #7612 comment 7260915351), so
//! this layer does not substitute signed content time or the current clock.
//!
//! Talk-page discussions on notes (#5834) join the same graph through
//! relationships the #5831 record already allows, so no amendment is needed:
//!
//! - A top-level post on a note's talk page is a `post` node that `mentions`
//!   the note. It is the thread's root, so `threads-for-object` on the note
//!   returns it and `backlinks` on the note lists it.
//! - A reply is a `reply` node that its thread's root post `contains`. A
//!   reply's root is found by following parent posts on the same talk page.
//!   A reply whose chain does not reach a top-level post on that page (its
//!   parent never arrived here) is projected as a root post of its own, so it
//!   is never silently dropped and never grafted onto the wrong thread.
//! - Every post is `authored-by` the key that signed it.
//!
//! Forks (#5833 §3.3–4) are derived lineage nodes, keyed by the stable
//! note and branch-start revision. Each points `forked-from` its source
//! **version**, `authored-by` its branch signer, and `edited-as` the versions
//! in its maximal unbranched path. `history-for-object(note)` keeps every
//! version; walking a source version's history discovers its forks, whose
//! history then lists their versions. Merges are not forks, and do not erase
//! the fork nodes of the lineages they join. No persisted identity is added.
//!
//! A post on a note this reader may not read never enters the graph. A
//! superseded post stays a node: the talk record keeps the original listed.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::navigation::{Edge, EdgeKind, GraphError, NavGraph, Node, NodeId, NodeKind};
use id_core::id_shape::ContentId;
use id_core::waiting::AuthorKey;
use p2panda_core::Hash;

use crate::note_links::LinkProjection;
use crate::note_projections::CanRead;
use crate::notes::NoteRecord;

/// Why the note subgraph could not be projected.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoteGraphError {
    /// A node or edge has no durable first-receipt timestamp.
    #[error("event {0} has no first-receipt timestamp")]
    MissingReceiptTime(Hash),
    /// The canonical graph refused the projected typed relation.
    #[error("navigation graph refused a note relation: {0:?}")]
    Graph(GraphError),
}

/// One talk-page post on a note, as navigation projects it.
///
/// The caller supplies only posts it has already judged valid on that note's
/// talk page: verified, attributed to their signer, inside the note's group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalkPostRef {
    /// The event that carries the post. Its first receipt time orders the
    /// post's node and edges.
    pub event: Hash,
    /// The note whose talk page holds the post.
    pub note: Hash,
    /// The post's content ID.
    pub post_id: ContentId,
    /// The post this one replies to, if any.
    pub parent: Option<ContentId>,
    /// The key that signed the post.
    pub author: AuthorKey,
}

/// Builds the note, version, author and reference portion of one navigation
/// snapshot, with no talk-page posts. See [`project_navigation_subgraph`].
///
/// # Errors
///
/// As [`project_navigation_subgraph`].
pub fn project_note_subgraph(
    notes: &[NoteRecord],
    links: &LinkProjection,
    receipt_at: &dyn Fn(&Hash) -> Option<u64>,
    can_read: &CanRead<'_>,
) -> Result<NavGraph, NoteGraphError> {
    project_navigation_subgraph(notes, links, &[], receipt_at, can_read)
}

/// Builds one navigation snapshot: notes, versions, authors, references and
/// the talk-page threads on the notes.
///
/// `receipt_at` resolves an event ID to its durable first-receipt timestamp;
/// `can_read` filters the note set before any node or edge enters the
/// returned graph.
///
/// Oracle: #5831 decisions 1, 4, 6 and 7. The graph contains only typed note
/// relationships, sorts from stable receipt timestamps, and omits links and
/// talk posts whose note is hidden from this reader.
///
/// # Errors
///
/// [`NoteGraphError::MissingReceiptTime`] when a visible event has no
/// first-receipt time, and [`NoteGraphError::Graph`] when the canonical graph
/// refuses a projected relation.
pub fn project_navigation_subgraph(
    notes: &[NoteRecord],
    links: &LinkProjection,
    talk: &[TalkPostRef],
    receipt_at: &dyn Fn(&Hash) -> Option<u64>,
    can_read: &CanRead<'_>,
) -> Result<NavGraph, NoteGraphError> {
    let visible_notes: BTreeMap<Hash, &NoteRecord> = notes
        .iter()
        .filter(|note| can_read(&note.id))
        .map(|note| (note.id, note))
        .collect();

    // Resolve each signed event once. The resolver is expected to read one
    // EventStore snapshot, and caching keeps the graph internally consistent
    // even if a caller supplies a stateful closure.
    let mut receipt_times = BTreeMap::new();
    for note in visible_notes.values() {
        remember_receipt_time(&mut receipt_times, note.id, receipt_at)?;
        for revision in &note.revisions {
            remember_receipt_time(&mut receipt_times, revision.id, receipt_at)?;
        }
    }
    for link in links.edges() {
        if visible_notes.contains_key(&link.source) && visible_notes.contains_key(&link.target) {
            remember_receipt_time(&mut receipt_times, link.id, receipt_at)?;
        }
    }
    // One post per (note, post ID): the same signed post carried twice is one
    // post, and the earliest carrier by event ID stands, whatever the input order.
    let mut visible_posts = BTreeMap::<(Hash, String), &TalkPostRef>::new();
    for post in talk
        .iter()
        .filter(|post| visible_notes.contains_key(&post.note))
    {
        visible_posts
            .entry((post.note, post.post_id.to_string()))
            .and_modify(|held| {
                if post.event < held.event {
                    *held = post;
                }
            })
            .or_insert(post);
    }
    for post in visible_posts.values() {
        remember_receipt_time(&mut receipt_times, post.event, receipt_at)?;
    }

    let mut graph = NavGraph::new();
    let mut actor_times = BTreeMap::<AuthorKey, u64>::new();
    let mut revisions = Vec::new();

    for note in visible_notes.values() {
        graph
            .insert_node(Node {
                id: note_id(note.id),
                kind: NodeKind::Note,
                created_at: receipt_times[&note.id],
                disputed: false,
            })
            .map_err(NoteGraphError::Graph)?;

        let mut note_revisions: Vec<_> = note.revisions.iter().collect();
        note_revisions.sort_by_key(|revision| revision.id);
        for revision in note_revisions {
            let created_at = receipt_times[&revision.id];
            actor_times
                .entry(revision.author)
                .and_modify(|earliest| *earliest = (*earliest).min(created_at))
                .or_insert(created_at);
            revisions.push((note.id, revision.id, revision.author, created_at));
            graph
                .insert_node(Node {
                    id: version_id(revision.id),
                    kind: NodeKind::Version,
                    created_at,
                    disputed: false,
                })
                .map_err(NoteGraphError::Graph)?;
        }
    }

    for post in visible_posts.values() {
        let created_at = receipt_times[&post.event];
        actor_times
            .entry(post.author)
            .and_modify(|earliest| *earliest = (*earliest).min(created_at))
            .or_insert(created_at);
    }

    for (author, created_at) in actor_times {
        graph
            .insert_node(Node {
                id: actor_id(&author),
                kind: NodeKind::Actor,
                created_at,
                disputed: false,
            })
            .map_err(NoteGraphError::Graph)?;
    }

    for (note, revision, author, created_at) in revisions {
        let version = version_id(revision);
        graph
            .insert_edge(Edge {
                kind: EdgeKind::EditedAs,
                from: note_id(note),
                to: version.clone(),
                created_at,
                part_anchor: None,
                disputed: false,
            })
            .map_err(NoteGraphError::Graph)?;
        graph
            .insert_edge(Edge {
                kind: EdgeKind::AuthoredBy,
                from: version,
                to: actor_id(&author),
                created_at,
                part_anchor: None,
                disputed: false,
            })
            .map_err(NoteGraphError::Graph)?;
    }

    for note in visible_notes.values() {
        project_fork_lineages(&mut graph, note, &receipt_times)?;
    }

    // The v1 graph models a relationship, not every authored occurrence.
    // Multiple active note.link events with the same typed endpoints collapse
    // to one reference, ordered at the first current assertion.
    let mut reference_edges = BTreeMap::<(NodeId, NodeId), Edge>::new();
    for link in links.edges() {
        if !visible_notes.contains_key(&link.source) || !visible_notes.contains_key(&link.target) {
            continue;
        }
        let from = note_id(link.source);
        let to = link.pin.map_or_else(|| note_id(link.target), version_id);
        let candidate = Edge {
            kind: EdgeKind::References,
            from: from.clone(),
            to: to.clone(),
            created_at: receipt_times[&link.id],
            part_anchor: None,
            disputed: false,
        };
        reference_edges
            .entry((from, to))
            .and_modify(|held| {
                if candidate.created_at < held.created_at {
                    *held = candidate.clone();
                }
            })
            .or_insert(candidate);
    }
    for edge in reference_edges.into_values() {
        graph.insert_edge(edge).map_err(NoteGraphError::Graph)?;
    }
    project_talk_threads(&mut graph, &visible_posts, &receipt_times)?;
    Ok(graph)
}

/// Projects the branch-start lineages of #5833 §3.3–4 without introducing
/// signed events or note identities. Count children from the whole DAG, not
/// its heads: merging does not erase a historical fork. A merge starts a new
/// lineage, but is not a fork. Receipt order never determines DAG shape.
fn project_fork_lineages(
    graph: &mut NavGraph,
    note: &NoteRecord,
    receipt_times: &BTreeMap<Hash, u64>,
) -> Result<(), NoteGraphError> {
    let revisions: BTreeMap<_, _> = note.revisions.iter().map(|r| (r.id, r)).collect();
    let mut children = BTreeMap::<Hash, BTreeSet<Hash>>::new();
    for revision in revisions.values() {
        for parent in &revision.parents {
            children.entry(*parent).or_default().insert(revision.id);
        }
    }
    for start in revisions.values() {
        let [source] = start.parents.as_slice() else {
            // The create and merges are not branching revisions.
            continue;
        };
        if children.get(source).is_none_or(|next| next.len() < 2) {
            continue;
        }
        let fork = fork_id(note.id, start.id);
        let created_at = receipt_times[&start.id];
        graph
            .insert_node(Node {
                id: fork.clone(),
                kind: NodeKind::Fork,
                created_at,
                disputed: false,
            })
            .map_err(NoteGraphError::Graph)?;
        for (kind, to) in [
            (EdgeKind::ForkedFrom, version_id(*source)),
            (EdgeKind::AuthoredBy, actor_id(&start.author)),
        ] {
            graph
                .insert_edge(Edge {
                    kind,
                    from: fork.clone(),
                    to,
                    created_at,
                    part_anchor: None,
                    disputed: false,
                })
                .map_err(NoteGraphError::Graph)?;
        }
        // EditedAs exposes the maximal unbranched path from the conceptual
        // fork. Stop before a merge or another branch-start, preserving the
        // partition defined by §3.3. The stable note still owns every version.
        let mut revision = *start;
        loop {
            graph
                .insert_edge(Edge {
                    kind: EdgeKind::EditedAs,
                    from: fork.clone(),
                    to: version_id(revision.id),
                    created_at: receipt_times[&revision.id],
                    part_anchor: None,
                    disputed: false,
                })
                .map_err(NoteGraphError::Graph)?;
            let Some(next) = children.get(&revision.id).filter(|next| next.len() == 1) else {
                break;
            };
            let Some(child) = next.first().and_then(|id| revisions.get(id)) else {
                break;
            };
            if child.parents.len() != 1 {
                break;
            }
            revision = child;
        }
    }
    Ok(())
}

/// Adds the talk-page threads to `graph` (see the module documentation).
fn project_talk_threads(
    graph: &mut NavGraph,
    posts: &BTreeMap<(Hash, String), &TalkPostRef>,
    receipt_times: &BTreeMap<Hash, u64>,
) -> Result<(), NoteGraphError> {
    let roots: BTreeMap<&(Hash, String), Option<&(Hash, String)>> = posts
        .keys()
        .map(|key| (key, thread_root(posts, key)))
        .collect();

    for (key, post) in posts {
        let kind = if roots[key].is_some() {
            NodeKind::Reply
        } else {
            NodeKind::Post
        };
        graph
            .insert_node(Node {
                id: talk_id(&key.1),
                kind,
                created_at: receipt_times[&post.event],
                disputed: false,
            })
            .map_err(NoteGraphError::Graph)?;
    }
    for (key, post) in posts {
        let created_at = receipt_times[&post.event];
        let edge = match roots[key] {
            None => Edge {
                kind: EdgeKind::Mentions,
                from: talk_id(&key.1),
                to: note_id(post.note),
                created_at,
                part_anchor: None,
                disputed: false,
            },
            Some(root) => Edge {
                kind: EdgeKind::Contains,
                from: talk_id(&root.1),
                to: talk_id(&key.1),
                created_at,
                part_anchor: None,
                disputed: false,
            },
        };
        graph.insert_edge(edge).map_err(NoteGraphError::Graph)?;
        graph
            .insert_edge(Edge {
                kind: EdgeKind::AuthoredBy,
                from: talk_id(&key.1),
                to: actor_id(&post.author),
                created_at,
                part_anchor: None,
                disputed: false,
            })
            .map_err(NoteGraphError::Graph)?;
    }
    Ok(())
}

/// The top-level post whose thread holds the post at `key`, or `None` when
/// that post is itself a thread root: a top-level post, or a reply whose
/// parent chain leaves the talk page or loops before reaching one.
fn thread_root<'k>(
    posts: &'k BTreeMap<(Hash, String), &TalkPostRef>,
    key: &(Hash, String),
) -> Option<&'k (Hash, String)> {
    let mut seen = BTreeSet::from([key.1.clone()]);
    let mut parent = posts.get(key)?.parent?;
    loop {
        let (parent_key, parent_post) = posts.get_key_value(&(key.0, parent.to_string()))?;
        if !seen.insert(parent_key.1.clone()) {
            return None;
        }
        match parent_post.parent {
            None => return Some(parent_key),
            Some(next) => parent = next,
        }
    }
}

fn remember_receipt_time(
    times: &mut BTreeMap<Hash, u64>,
    event: Hash,
    receipt_at: &dyn Fn(&Hash) -> Option<u64>,
) -> Result<(), NoteGraphError> {
    if let std::collections::btree_map::Entry::Vacant(entry) = times.entry(event) {
        let received_at = receipt_at(&event).ok_or(NoteGraphError::MissingReceiptTime(event))?;
        entry.insert(received_at);
    }
    Ok(())
}

fn note_id(hash: Hash) -> NodeId {
    NodeId::new(hash.to_hex())
}

fn version_id(revision: Hash) -> NodeId {
    NodeId::new(format!("version:{}", revision.to_hex()))
}

// Fixed-width hashes and a distinct namespace encode the ordered pair
// unambiguously; this is a derived navigation ID, never a persisted identity.
fn fork_id(note: Hash, branch_start: Hash) -> NodeId {
    NodeId::new(format!("fork:{}:{}", note.to_hex(), branch_start.to_hex()))
}

fn actor_id(author: &[u8; 32]) -> NodeId {
    NodeId::new(format!("actor:{}", hex::encode(author)))
}

fn talk_id(post_id: &str) -> NodeId {
    NodeId::new(format!("talk:{post_id}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use id_core::graph::navigation::{
        Bounds, Direction, Request, backlinks, history_for_object, neighbors, threads_for_object,
    };
    use id_core::id_shape::HashProfile;
    use id_core::waiting::AuthorKey;
    use proptest::prelude::*;

    use super::*;
    use crate::documents::DocumentRef;
    use crate::note_links::{AppliedLink, NoteLinkOp, project_links};
    use crate::notes::{AppliedNote, NoteOp, fold_notes};

    fn hash(byte: u8) -> Hash {
        Hash::from_bytes([byte; 32])
    }

    fn author(byte: u8) -> AuthorKey {
        [byte; 32]
    }

    fn content(bytes: &[u8]) -> DocumentRef {
        DocumentRef::for_bytes("text/markdown", bytes).unwrap()
    }

    fn create(id: u8, signer: u8) -> AppliedNote {
        AppliedNote {
            id: hash(id),
            author: author(signer),
            op: NoteOp::Create {
                content: content(b"note"),
            },
        }
    }

    fn revise(id: u8, note: u8, signer: u8, parent: u8) -> AppliedNote {
        AppliedNote {
            id: hash(id),
            author: author(signer),
            op: NoteOp::Revise {
                note: hash(note),
                content: content(b"revised"),
                parents: vec![hash(parent)],
                proposal: None,
            },
        }
    }

    // Oracle: #5833 §3.3–4: both children start persistent fork lineages;
    // a merge starts a lineage but is not itself a fork. IDs deliberately do
    // not follow causal order. All receipts tie (#5831 deterministic cursors).
    fn fork_fixture() -> Vec<NoteRecord> {
        let mut merge = revise(4, 1, 4, 2);
        if let NoteOp::Revise { parents, .. } = &mut merge.op {
            *parents = vec![hash(2), hash(3)];
        }
        fold_notes(&[
            create(1, 1),
            revise(9, 1, 2, 1),
            revise(3, 1, 3, 1),
            revise(2, 1, 2, 9),
            merge,
            revise(5, 1, 4, 4),
        ])
        .unwrap()
    }

    fn expected_fork(note: u8, start: u8) -> NodeId {
        NodeId::new(format!(
            "fork:{}:{}",
            hash(note).to_hex(),
            hash(start).to_hex()
        ))
    }

    #[test]
    fn fork_history_preserves_branch_lineages_after_merge_and_walks_tied_receipts() {
        let notes = fork_fixture();
        let links = project_links(&notes, &[]).unwrap();
        let graph = project_note_subgraph(&notes, &links, &|_| Some(7), &|_| true).unwrap();
        let mut request = Request::new(version_id(hash(1)), 1);
        let mut forks = Vec::new();
        loop {
            let page = history_for_object(&graph, &request, &|_| true, &Bounds::default()).unwrap();
            assert!(page.truncated.is_none());
            for step in page.items {
                assert_eq!(step.node.kind, NodeKind::Fork);
                assert_eq!(step.node.created_at, 7);
                assert_eq!(step.edge.kind, EdgeKind::ForkedFrom);
                assert_eq!(step.edge.to, version_id(hash(1)));
                forks.push(step.node.id);
            }
            match page.next {
                Some(cursor) => request = request.after(cursor),
                None => break,
            }
        }
        assert_eq!(forks, vec![expected_fork(1, 3), expected_fork(1, 9)]);
        assert!(graph.node(&expected_fork(1, 4)).is_none());
        assert!(graph.node(&expected_fork(1, 5)).is_none());
        // The stable object's existing version history stays unchanged. Clients
        // discover forks by walking a source version in that canonical history.
        let history = history_for_object(
            &graph,
            &Request::new(note_id(hash(1)), 20),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(history.items.len(), 6);
        let lineage = history_for_object(
            &graph,
            &Request::new(expected_fork(1, 9), 20),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        let versions: BTreeSet<_> = lineage
            .items
            .iter()
            .map(|step| step.node.id.clone())
            .collect();
        assert_eq!(
            versions,
            BTreeSet::from([version_id(hash(9)), version_id(hash(2))])
        );
        let authors = neighbors(
            &graph,
            &Request::new(expected_fork(1, 9), 10)
                .with_edge_kinds([EdgeKind::AuthoredBy])
                .with_direction(Direction::Out),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(authors.items[0].node.id, actor_id(&author(2)));
    }

    #[test]
    fn concurrent_heads_are_forks_but_single_child_edits_are_not() {
        // Oracle: #5833 §3.3–5: no winner is chosen between concurrent heads.
        let events = [create(1, 1), revise(9, 1, 2, 1), revise(3, 1, 3, 1)];
        let notes = fold_notes(&events).unwrap();
        let links = project_links(&notes, &[]).unwrap();
        let graph = project_note_subgraph(&notes, &links, &|_| Some(8), &|_| true).unwrap();
        assert_eq!(
            graph.node(&expected_fork(1, 9)).unwrap().kind,
            NodeKind::Fork
        );
        assert_eq!(
            graph.node(&expected_fork(1, 3)).unwrap().kind,
            NodeKind::Fork
        );
        let notes = fold_notes(&events[..2]).unwrap();
        let graph = project_note_subgraph(&notes, &links, &|_| Some(8), &|_| true).unwrap();
        assert!(graph.node(&expected_fork(1, 9)).is_none());
    }

    #[test]
    fn nested_branch_stops_the_prior_fork_lineage() {
        // Oracle: #5833 §3.3 partitions at every branching parent, even when
        // another child is a merge; merge revisions themselves are not forks.
        let mut merge = revise(4, 1, 4, 2);
        if let NoteOp::Revise { parents, .. } = &mut merge.op {
            *parents = vec![hash(2), hash(3)];
        }
        let notes = fold_notes(&[
            create(1, 1),
            revise(9, 1, 2, 1),
            revise(3, 1, 3, 1),
            revise(2, 1, 2, 9),
            revise(6, 1, 3, 2),
            revise(7, 1, 4, 2),
            merge,
        ])
        .unwrap();
        let links = project_links(&notes, &[]).unwrap();
        let graph = project_note_subgraph(&notes, &links, &|_| Some(7), &|_| true).unwrap();
        let lineage = history_for_object(
            &graph,
            &Request::new(expected_fork(1, 9), 20),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(lineage.items.len(), 2);
        let forks = history_for_object(
            &graph,
            &Request::new(version_id(hash(2)), 20),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(
            forks
                .items
                .iter()
                .map(|step| step.node.id.clone())
                .collect::<Vec<_>>(),
            vec![expected_fork(1, 6), expected_fork(1, 7)]
        );
        assert!(graph.node(&expected_fork(1, 4)).is_none());
    }

    #[test]
    fn unreadable_forks_need_no_receipts_and_reveal_no_identifiers() {
        // Oracle: #5831 visibility invariant: filter before deriving anything.
        let notes = fork_fixture();
        let links = project_links(&notes, &[]).unwrap();
        let graph = project_note_subgraph(&notes, &links, &|_| None, &|_| false).unwrap();
        assert_eq!(graph.node_count(), 0);
    }

    proptest::proptest! {
        #[test]
        fn fork_projection_ignores_revision_order_and_receipt_order(seed: u64) {
            // Oracle: #5833 pure DAG partition, #5831 stable IDs/receipt ordering.
            let mut notes = fork_fixture();
            let shift = (seed % notes[0].revisions.len() as u64) as usize;
            notes[0].revisions.rotate_left(shift);
            if seed & 1 == 1 { notes[0].revisions.reverse(); }
            let links = project_links(&notes, &[]).unwrap();
            let graph = project_note_subgraph(&notes, &links, &|id| Some(u64::from(id.to_hex().as_bytes()[1]) ^ seed), &|_| true).unwrap();
            for start in [3, 9] {
                let fork = expected_fork(1, start);
                let expected_time = u64::from(hash(start).to_hex().as_bytes()[1]) ^ seed;
                let node = graph.node(&fork).unwrap();
                prop_assert_eq!(node.kind, NodeKind::Fork);
                prop_assert_eq!(node.created_at, expected_time);
                let source = neighbors(&graph, &Request::new(fork.clone(), 20)
                    .with_edge_kinds([EdgeKind::ForkedFrom]).with_direction(Direction::Out),
                    &|_| true, &Bounds::default()).unwrap();
                prop_assert_eq!(source.items.len(), 1);
                prop_assert_eq!(source.items[0].edge.created_at, expected_time);
                prop_assert_eq!(&source.items[0].node.id, &version_id(hash(1)));
                let versions = history_for_object(&graph, &Request::new(fork, 20),
                    &|_| true, &Bounds::default()).unwrap();
                for step in versions.items {
                    prop_assert_eq!(step.edge.created_at, step.node.created_at);
                }
            }
            prop_assert!(graph.node(&expected_fork(1, 4)).is_none());
            prop_assert_eq!(fork_id(hash(1), hash(9)), expected_fork(1, 9));
            prop_assert_ne!(fork_id(hash(1), hash(9)), fork_id(hash(10), hash(9)));
            let baseline = project_note_subgraph(&fork_fixture(), &links, &|id| Some(u64::from(id.to_hex().as_bytes()[1]) ^ seed), &|_| true).unwrap();
            for target in [note_id(hash(1)), version_id(hash(1)), expected_fork(1, 3), expected_fork(1, 9)] {
                let request = Request::new(target, 20);
                prop_assert_eq!(
                    history_for_object(&graph, &request, &|_| true, &Bounds::default()).unwrap(),
                    history_for_object(&baseline, &request, &|_| true, &Bounds::default()).unwrap()
                );
            }
        }
    }

    fn link(id: u8, revision: u8, pin: Option<u8>) -> AppliedLink {
        AppliedLink {
            id: hash(id),
            author: author(1),
            op: NoteLinkOp::Assert {
                source: hash(1),
                revision: hash(revision),
                target: hash(10),
                surface: "target".to_owned(),
                pin: pin.map(hash),
            },
        }
    }

    fn fixture() -> (Vec<NoteRecord>, LinkProjection, BTreeMap<Hash, u64>) {
        let notes = fold_notes(&[create(1, 1), revise(2, 1, 2, 1), create(10, 3)]).unwrap();
        let links = project_links(&notes, &[link(20, 2, None), link(21, 2, Some(10))]).unwrap();
        let times = BTreeMap::from([
            (hash(1), 10),
            (hash(2), 30),
            (hash(10), 20),
            (hash(20), 40),
            (hash(21), 50),
        ]);
        (notes, links, times)
    }

    #[test]
    fn note_subgraph_projects_revisions_authors_and_pinned_references() {
        let (notes, links, times) = fixture();
        let receipt_at = |id: &Hash| times.get(id).copied();
        let can_read = |_id: &Hash| true;
        let graph = project_note_subgraph(&notes, &links, &receipt_at, &can_read).unwrap();

        // Oracle: #5831's note subgraph has two note objects, three edit
        // states, and two authors; references target the note or its pinned
        // version but never duplicate the same typed endpoint pair.
        assert_eq!(graph.node_count(), 8);

        let history = history_for_object(
            &graph,
            &Request::new(note_id(hash(1)), 10),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(history.items.len(), 2);
        assert_eq!(history.items[0].edge.created_at, 10);
        assert_eq!(history.items[1].edge.created_at, 30);
        assert_eq!(history.items[0].node.id, version_id(hash(1)));
        assert_eq!(history.items[1].node.id, version_id(hash(2)));

        let note_backlinks = backlinks(
            &graph,
            &Request::new(note_id(hash(10)), 10),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(note_backlinks.items.len(), 1);
        assert_eq!(note_backlinks.items[0].edge.kind, EdgeKind::References);
        assert_eq!(note_backlinks.items[0].edge.created_at, 40);

        let pinned_backlinks = backlinks(
            &graph,
            &Request::new(version_id(hash(10)), 10),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(pinned_backlinks.items.len(), 1);
        assert_eq!(pinned_backlinks.items[0].edge.created_at, 50);

        let reference_neighbors = neighbors(
            &graph,
            &Request::new(note_id(hash(1)), 10)
                .with_edge_kinds([EdgeKind::References])
                .with_direction(Direction::Out),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(reference_neighbors.items.len(), 2);
    }

    #[test]
    fn note_subgraph_hides_edges_to_unreadable_notes() {
        let (notes, links, times) = fixture();
        let receipt_at = |id: &Hash| times.get(id).copied();
        let can_read = |id: &Hash| *id != hash(10);
        let graph = project_note_subgraph(&notes, &links, &receipt_at, &can_read).unwrap();
        let references = neighbors(
            &graph,
            &Request::new(note_id(hash(1)), 10)
                .with_edge_kinds([EdgeKind::References])
                .with_direction(Direction::Out),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        assert!(references.items.is_empty());
        assert_eq!(graph.node_count(), 5);
    }

    proptest::proptest! {
        #[test]
        fn note_subgraph_is_permutation_invariant(reverse_notes: bool, reverse_links: bool) {
            let mut note_events = vec![create(1, 1), revise(2, 1, 2, 1), create(10, 3)];
            let mut link_events = vec![link(20, 2, None), link(21, 2, Some(10))];
            if reverse_notes {
                note_events.reverse();
            }
            if reverse_links {
                link_events.reverse();
            }
            let notes = fold_notes(&note_events).unwrap();
            let links = project_links(&notes, &link_events).unwrap();
            let times = BTreeMap::from([
                (hash(1), 10),
                (hash(2), 30),
                (hash(10), 20),
                (hash(20), 40),
                (hash(21), 50),
            ]);
            let receipt_at = |id: &Hash| times.get(id).copied();
            let can_read = |_id: &Hash| true;
            let graph = project_note_subgraph(&notes, &links, &receipt_at, &can_read).unwrap();

            let history = history_for_object(
                &graph,
                &Request::new(note_id(hash(1)), 10),
                &|_id| true,
                &Bounds::default(),
            )
            .unwrap();
            let backlinks = backlinks(
                &graph,
                &Request::new(note_id(hash(10)), 10),
                &|_id| true,
                &Bounds::default(),
            )
            .unwrap();
            prop_assert_eq!(history.items.len(), 2);
            prop_assert_eq!(history.items[0].edge.created_at, 10);
            prop_assert_eq!(history.items[1].edge.created_at, 30);
            prop_assert_eq!(backlinks.items.len(), 1);
            prop_assert_eq!(backlinks.items[0].edge.created_at, 40);
            prop_assert_eq!(graph.node_count(), 8);
        }
    }

    #[test]
    fn note_subgraph_requires_first_receipt_time_for_visible_events() {
        let (notes, links, times) = fixture();
        let receipt_at = |id: &Hash| times.get(id).copied().filter(|_| *id != hash(21));
        let can_read = |_id: &Hash| true;
        let error = project_note_subgraph(&notes, &links, &receipt_at, &can_read).unwrap_err();
        assert_eq!(error, NoteGraphError::MissingReceiptTime(hash(21)));
    }

    fn post_id(byte: u8) -> ContentId {
        ContentId::new(HashProfile::RawBlake3_256, [byte; 32])
    }

    fn talk(event: u8, note: u8, post: u8, parent: Option<u8>, signer: u8) -> TalkPostRef {
        TalkPostRef {
            event: hash(event),
            note: hash(note),
            post_id: post_id(post),
            parent: parent.map(post_id),
            author: author(signer),
        }
    }

    fn talk_node(post: u8) -> NodeId {
        talk_id(&post_id(post).to_string())
    }

    /// Two threads on note 1 (a reply under the first, a reply to that reply, and an orphan
    /// whose parent never arrived) and one thread on the unreadable-in-some-tests note 10.
    fn talk_fixture() -> (Vec<TalkPostRef>, BTreeMap<Hash, u64>) {
        let posts = vec![
            talk(60, 1, 1, None, 4),
            talk(61, 1, 2, Some(1), 5),
            talk(62, 1, 3, Some(2), 4),
            talk(63, 1, 4, None, 5),
            talk(64, 1, 5, Some(99), 4),
            talk(65, 10, 6, None, 4),
        ];
        let (_, _, mut times) = fixture();
        times.extend([
            (hash(60), 60),
            (hash(61), 61),
            (hash(62), 62),
            (hash(63), 63),
            (hash(64), 64),
            (hash(65), 65),
        ]);
        (posts, times)
    }

    #[test]
    fn talk_threads_on_a_note_are_its_threads() {
        let (notes, links, _) = fixture();
        let (posts, times) = talk_fixture();
        let receipt_at = |id: &Hash| times.get(id).copied();
        let can_read = |_id: &Hash| true;
        let graph =
            project_navigation_subgraph(&notes, &links, &posts, &receipt_at, &can_read).unwrap();

        // Oracle: #5831 decision 1 types. A top-level post is a post, a reply is a reply,
        // and every edge used is one the record's table allows (insert would refuse it).
        assert_eq!(graph.node(&talk_node(1)).unwrap().kind, NodeKind::Post);
        assert_eq!(graph.node(&talk_node(2)).unwrap().kind, NodeKind::Reply);
        assert_eq!(graph.node(&talk_node(3)).unwrap().kind, NodeKind::Reply);
        assert_eq!(graph.node(&talk_node(4)).unwrap().kind, NodeKind::Post);
        // The orphan is a root of its own, never dropped and never grafted.
        assert_eq!(graph.node(&talk_node(5)).unwrap().kind, NodeKind::Post);

        // Oracle: #5831 threads-for-object. The note's threads are its root posts in
        // (created_at, id) order.
        let threads = threads_for_object(
            &graph,
            &Request::new(note_id(hash(1)), 10),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        let roots: Vec<_> = threads.items.iter().map(|node| node.id.clone()).collect();
        assert_eq!(roots, vec![talk_node(1), talk_node(4), talk_node(5)]);

        // A reply's thread is its root post, through a reply to a reply.
        let threads = threads_for_object(
            &graph,
            &Request::new(talk_node(3), 10),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(threads.items.len(), 1);
        assert_eq!(threads.items[0].id, talk_node(1));

        // The root post contains both replies, and each post is authored by its signer.
        let contained = neighbors(
            &graph,
            &Request::new(talk_node(1), 10)
                .with_edge_kinds([EdgeKind::Contains])
                .with_direction(Direction::Out),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        let replies: Vec<_> = contained
            .items
            .iter()
            .map(|step| step.node.id.clone())
            .collect();
        assert_eq!(replies, vec![talk_node(2), talk_node(3)]);
        let authors = neighbors(
            &graph,
            &Request::new(talk_node(2), 10)
                .with_edge_kinds([EdgeKind::AuthoredBy])
                .with_direction(Direction::Out),
            &|_id| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(authors.items[0].node.id, actor_id(&author(5)));
    }

    #[test]
    fn talk_posts_on_unreadable_notes_never_enter_the_graph() {
        let (notes, links, _) = fixture();
        let (posts, times) = talk_fixture();
        let receipt_at = |id: &Hash| times.get(id).copied();
        let can_read = |id: &Hash| *id != hash(10);
        let graph =
            project_navigation_subgraph(&notes, &links, &posts, &receipt_at, &can_read).unwrap();
        // Oracle: #5831 decision 7 (visibility). The post on note 10 is absent, and its
        // event needs no receipt time because it is never projected.
        assert!(graph.node(&talk_node(6)).is_none());
        let receipt_at = |id: &Hash| times.get(id).copied().filter(|_| *id != hash(65));
        assert!(
            project_navigation_subgraph(&notes, &links, &posts, &receipt_at, &can_read).is_ok()
        );
    }

    #[test]
    fn talk_posts_need_a_receipt_time_and_dedupe_by_post() {
        let (notes, links, _) = fixture();
        let (mut posts, mut times) = talk_fixture();
        let receipt_at = |id: &Hash| times.get(id).copied().filter(|_| *id != hash(61));
        let can_read = |_id: &Hash| true;
        let error = project_navigation_subgraph(&notes, &links, &posts, &receipt_at, &can_read)
            .unwrap_err();
        assert_eq!(error, NoteGraphError::MissingReceiptTime(hash(61)));

        // The same post carried by a second event is one node, ordered by the earlier carrier.
        posts.push(talk(59, 1, 1, None, 4));
        times.insert(hash(59), 59);
        let receipt_at = |id: &Hash| times.get(id).copied();
        let graph =
            project_navigation_subgraph(&notes, &links, &posts, &receipt_at, &can_read).unwrap();
        assert_eq!(graph.node(&talk_node(1)).unwrap().created_at, 59);
    }

    proptest::proptest! {
        #[test]
        fn talk_threads_are_permutation_invariant(seed: u64) {
            let (notes, links, _) = fixture();
            let (mut posts, times) = talk_fixture();
            let shift = usize::try_from(seed % posts.len() as u64).unwrap();
            posts.rotate_left(shift);
            if seed & 1 == 1 {
                posts.reverse();
            }
            let receipt_at = |id: &Hash| times.get(id).copied();
            let can_read = |_id: &Hash| true;
            let graph =
                project_navigation_subgraph(&notes, &links, &posts, &receipt_at, &can_read).unwrap();
            let threads = threads_for_object(
                &graph,
                &Request::new(note_id(hash(1)), 10),
                &|_id| true,
                &Bounds::default(),
            )
            .unwrap();
            let roots: Vec<_> = threads.items.iter().map(|node| node.id.clone()).collect();
            prop_assert_eq!(roots, vec![talk_node(1), talk_node(4), talk_node(5)]);
            prop_assert_eq!(graph.node(&talk_node(3)).unwrap().kind, NodeKind::Reply);
        }
    }
}
