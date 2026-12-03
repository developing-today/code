//! The note/reference subgraph projection for native navigation (#7612).
//!
//! This is the first store-backed slice of the canonical graph in
//! `id_core::graph::navigation`: notes, their edit states and authors, and
//! the current note-link projection. The caller supplies the EventStore's
//! first-receipt time by event ID (decision #7612 comment 7260915351), so
//! this layer does not substitute signed content time or the current clock.

use std::collections::BTreeMap;

use id_core::graph::navigation::{Edge, EdgeKind, GraphError, NavGraph, Node, NodeId, NodeKind};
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

/// Builds the note, version, author and reference portion of one navigation
/// snapshot. `receipt_at` resolves an event ID to its durable first-receipt
/// timestamp; `can_read` filters the note set before any node or edge enters
/// the returned graph.
///
/// Oracle: #5831 decisions 1, 4, 6 and 7. The graph contains only typed note
/// relationships, sorts from stable receipt timestamps, and omits links whose
/// source or target is hidden from this reader.
pub fn project_note_subgraph(
    notes: &[NoteRecord],
    links: &LinkProjection,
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

    let mut graph = NavGraph::new();
    let mut actor_times = BTreeMap::<AuthorKey, u64>::new();
    let mut revisions = Vec::new();

    for note in visible_notes.values() {
        graph
            .insert_node(Node {
                id: note_id(note.id),
                kind: NodeKind::Note,
                created_at: receipt_times[&note.id],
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
                })
                .map_err(NoteGraphError::Graph)?;
        }
    }

    for (author, created_at) in actor_times {
        graph
            .insert_node(Node {
                id: actor_id(&author),
                kind: NodeKind::Actor,
                created_at,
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
            })
            .map_err(NoteGraphError::Graph)?;
        graph
            .insert_edge(Edge {
                kind: EdgeKind::AuthoredBy,
                from: version,
                to: actor_id(&author),
                created_at,
            })
            .map_err(NoteGraphError::Graph)?;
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
    Ok(graph)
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

fn actor_id(author: &[u8; 32]) -> NodeId {
    NodeId::new(format!("actor:{}", hex::encode(author)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use id_core::graph::navigation::{
        Bounds, Direction, Request, backlinks, history_for_object, neighbors,
    };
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
}
