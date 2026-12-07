//! Add an authorized board view to the canonical native navigation snapshot.
//!
//! The facade owns both [`BoardGraph`] and [`BoardReceiptStore`], while the event
//! crate owns the note-only snapshot. This adapter joins those already-authorized
//! inputs without adding a second visibility decision or exposing hidden hashes.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use id_core::graph::navigation::{Edge, EdgeKind, NavGraph, Node, NodeId, NodeKind};

use super::{
    ArtifactHash, BoardGraph, BoardObject, BoardReceiptStore, BoardView, SignedBoardObject,
    ViewLayers,
};

/// Add the visible board, posts, and supported note relationships to `notes`.
///
/// `view` must be the caller's current composition for `layers`; a stale or
/// mismatched view is refused. Notes and exact note versions are included only
/// when the note snapshot already contains them, which is the caller's read
/// authorization boundary. Unsupported passage anchors are omitted because the
/// v1 navigation graph has no passage node or field with which to preserve their
/// signed selector.
///
/// Board nodes use the record's first durable local receipt as their order key.
/// Visible board records without a durable receipt are refused rather than being
/// assigned an inferred signer timestamp.
///
/// # Errors
///
/// Returns an error when the supplied view is stale, a visible board record has
/// no matching durable receipt, or a typed navigation insertion fails.
pub fn project_board_navigation(
    graph: &BoardGraph,
    receipts: &BoardReceiptStore,
    view: &BoardView,
    layers: &ViewLayers,
    mut notes: NavGraph,
) -> Result<NavGraph> {
    let current = graph
        .compose_view(&view.board, layers)
        .context("compose current board navigation view")?;
    if &current != view {
        bail!("board navigation view is stale or does not match its layers");
    }

    let mut visible = BTreeMap::<ArtifactHash, (&SignedBoardObject, u64)>::new();
    for hash in &view.objects {
        let Some(record) = graph.get(hash) else {
            bail!("composed board view contains an object absent from the verified graph");
        };
        if matches!(&record.object, BoardObject::Board(_) | BoardObject::Post(_)) {
            let Some((stored, at)) = receipts
                .get(hash)
                .with_context(|| format!("read durable receipt for visible board record {hash}"))?
            else {
                bail!("visible board record {hash} has no durable receipt");
            };
            if &stored != record {
                bail!("receipt store and verified board graph disagree for {hash}");
            }
            visible.insert(hash.clone(), (record, at));
        }
    }
    if !visible.contains_key(&view.board)
        || !matches!(
            visible.get(&view.board).map(|(record, _)| &record.object),
            Some(BoardObject::Board(_))
        )
    {
        bail!("composed board navigation view does not contain its board root");
    }

    for (hash, (record, at)) in &visible {
        let kind = match &record.object {
            BoardObject::Board(_) => NodeKind::Board,
            BoardObject::Post(post) if post.parent_post.is_some() => NodeKind::Reply,
            BoardObject::Post(_) => NodeKind::Post,
            _ => continue,
        };
        notes
            .insert_node(Node {
                id: object_id(hash),
                kind,
                created_at: *at,
                disputed: false,
            })
            .with_context(|| format!("insert visible board navigation node {hash}"))?;
        let actor = actor_id(&record.artifact.author);
        if notes.node(&actor).is_none() {
            notes
                .insert_node(Node {
                    id: actor.clone(),
                    kind: NodeKind::Actor,
                    created_at: *at,
                    disputed: false,
                })
                .context("insert board author navigation node")?;
        }
        notes
            .insert_edge(Edge {
                kind: EdgeKind::AuthoredBy,
                from: object_id(hash),
                to: actor,
                created_at: *at,
                part_anchor: None,
                disputed: false,
            })
            .with_context(|| format!("insert board author edge for {hash}"))?;
    }

    // BoardGraph computes containment only across a complete, visible parent
    // chain in this board and thread. It therefore cannot reclassify an orphan
    // reply as a root or bridge a hidden ancestor.
    for (container, member) in graph
        .visible_containment(&view.board, layers)
        .context("derive visible board containment")?
    {
        let Some((_, at)) = visible.get(&member) else {
            continue;
        };
        notes
            .insert_edge(Edge {
                kind: EdgeKind::Contains,
                from: object_id(&container),
                to: object_id(&member),
                created_at: *at,
                part_anchor: None,
                disputed: false,
            })
            .with_context(|| format!("insert visible containment for {member}"))?;
    }

    for (hash, (record, at)) in &visible {
        let BoardObject::Post(post) = &record.object else {
            continue;
        };
        let post_id = object_id(hash);
        if post.parent_post.is_none()
            && let Some(note_ref) = &post.note_ref
        {
            let note_id = object_id(&note_ref.object);
            if notes
                .node(&note_id)
                .is_some_and(|node| node.kind == NodeKind::Note)
            {
                notes
                    .insert_edge(Edge {
                        kind: EdgeKind::SharedAs,
                        from: note_id,
                        to: post_id.clone(),
                        created_at: *at,
                        part_anchor: None,
                        disputed: false,
                    })
                    .context("insert authorized shared-note edge")?;
            }
        }
        if post.parent_post.is_some() {
            if let Some(anchor) = &post.note_anchor {
                // A v1 edge to the exact signed version preserves the pin. A
                // passage selector has no v1 representation, so omit it rather
                // than silently broadening the edge to the whole note.
                if anchor.passage.is_none() {
                    let version_id = version_id(&anchor.version);
                    if notes
                        .node(&version_id)
                        .is_some_and(|node| node.kind == NodeKind::Version)
                    {
                        notes
                            .insert_edge(Edge {
                                kind: EdgeKind::AnchoredTo,
                                from: post_id,
                                to: version_id,
                                created_at: *at,
                                part_anchor: None,
                                disputed: false,
                            })
                            .context("insert authorized exact-version anchor")?;
                    }
                }
            }
        }
    }

    Ok(notes)
}

fn object_id(hash: &ArtifactHash) -> NodeId {
    NodeId::new(hash.as_str())
}

fn actor_id(author: &str) -> NodeId {
    NodeId::new(format!("actor:{author}"))
}

fn version_id(hash: &ArtifactHash) -> NodeId {
    NodeId::new(format!("version:{}", hash.as_str()))
}

#[cfg(test)]
mod tests {
    //! Oracle: the #19565 visibility contract. Only objects in the exact
    //! composed view enter the board snapshot, and note links require an
    //! authorized endpoint already present in the note navigation graph.

    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::boards::{Board, NoteRef, Post, SignedBoardObject, Supersede, Thread};

    fn id(hash: &ArtifactHash) -> NodeId {
        NodeId::new(hash.as_str())
    }

    fn signed(key: &SigningKey, object: BoardObject) -> SignedBoardObject {
        SignedBoardObject::sign(key, 1, "", object).unwrap()
    }

    fn public_key_hex(key: &SigningKey) -> String {
        key.verifying_key()
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn projects_only_composed_records_and_authorized_note_edges() {
        let key = SigningKey::from_bytes(&[17; 32]);
        let mut board_graph = BoardGraph::default();
        let board = board_graph
            .insert(signed(
                &key,
                BoardObject::Board(Board {
                    board_id: "projection-test".to_owned(),
                    forked_from: None,
                    theme_ref: None,
                    foreign_theme_mode: None,
                }),
            ))
            .unwrap();
        let thread = board_graph
            .insert(signed(
                &key,
                BoardObject::Thread(Thread {
                    board: board.clone(),
                    forum_ref: None,
                    rules_ref: None,
                    title: "thread".to_owned(),
                }),
            ))
            .unwrap();
        let thread_for_posts = thread.clone();
        let note = ArtifactHash::new("a".repeat(64)).unwrap();
        let hidden_note = ArtifactHash::new("b".repeat(64)).unwrap();
        let post = board_graph
            .insert(signed(
                &key,
                BoardObject::Post(Post {
                    board: board.clone(),
                    thread: thread_for_posts.clone(),
                    parent_post: None,
                    body: "visible post".to_owned(),
                    attachments: Vec::new(),
                    embed_ref: None,
                    note_ref: Some(NoteRef {
                        object: note.clone(),
                        home_server: "home.example".to_owned(),
                        pinned_version: ArtifactHash::new("c".repeat(64)).unwrap(),
                        pinned_content_hash: ArtifactHash::new("d".repeat(64)).unwrap(),
                        sharer: public_key_hex(&key),
                    }),
                    note_anchor: None,
                    note_view: None,
                    theme_ref: None,
                }),
            ))
            .unwrap();
        let hidden_post = board_graph
            .insert(signed(
                &key,
                BoardObject::Post(Post {
                    board: board.clone(),
                    thread: thread_for_posts.clone(),
                    parent_post: None,
                    body: "hidden post".to_owned(),
                    attachments: Vec::new(),
                    embed_ref: None,
                    note_ref: Some(NoteRef {
                        object: hidden_note.clone(),
                        home_server: "home.example".to_owned(),
                        pinned_version: ArtifactHash::new("e".repeat(64)).unwrap(),
                        pinned_content_hash: ArtifactHash::new("f".repeat(64)).unwrap(),
                        sharer: public_key_hex(&key),
                    }),
                    note_anchor: None,
                    note_view: None,
                    theme_ref: None,
                }),
            ))
            .unwrap();
        let unreadable_share = board_graph
            .insert(signed(
                &key,
                BoardObject::Post(Post {
                    board: board.clone(),
                    thread: thread_for_posts.clone(),
                    parent_post: None,
                    body: "share to an unreadable note".to_owned(),
                    attachments: Vec::new(),
                    embed_ref: None,
                    note_ref: Some(NoteRef {
                        object: hidden_note.clone(),
                        home_server: "home.example".to_owned(),
                        pinned_version: ArtifactHash::new("e".repeat(64)).unwrap(),
                        pinned_content_hash: ArtifactHash::new("f".repeat(64)).unwrap(),
                        sharer: public_key_hex(&key),
                    }),
                    note_anchor: None,
                    note_view: None,
                    theme_ref: None,
                }),
            ))
            .unwrap();
        let superseded_post = board_graph
            .insert(signed(
                &key,
                BoardObject::Post(Post {
                    board: board.clone(),
                    thread: thread_for_posts.clone(),
                    parent_post: None,
                    body: "superseded post".to_owned(),
                    attachments: Vec::new(),
                    embed_ref: None,
                    note_ref: None,
                    note_anchor: None,
                    note_view: None,
                    theme_ref: None,
                }),
            ))
            .unwrap();
        let replacement_post = board_graph
            .insert(signed(
                &key,
                BoardObject::Post(Post {
                    board: board.clone(),
                    thread: thread_for_posts.clone(),
                    parent_post: None,
                    body: "replacement post".to_owned(),
                    attachments: Vec::new(),
                    embed_ref: None,
                    note_ref: None,
                    note_anchor: None,
                    note_view: None,
                    theme_ref: None,
                }),
            ))
            .unwrap();
        let supersede = board_graph
            .insert(signed(
                &key,
                BoardObject::Supersede(Supersede {
                    board: board.clone(),
                    previous: superseded_post.clone(),
                    replacement: replacement_post.clone(),
                }),
            ))
            .unwrap();
        let visible_reply = board_graph
            .insert(signed(
                &key,
                BoardObject::Post(Post {
                    board: board.clone(),
                    thread: thread_for_posts,
                    parent_post: Some(hidden_post.clone()),
                    body: "visible reply with hidden parent".to_owned(),
                    attachments: Vec::new(),
                    embed_ref: None,
                    note_ref: Some(NoteRef {
                        object: note.clone(),
                        home_server: "home.example".to_owned(),
                        pinned_version: ArtifactHash::new("c".repeat(64)).unwrap(),
                        pinned_content_hash: ArtifactHash::new("d".repeat(64)).unwrap(),
                        sharer: public_key_hex(&key),
                    }),
                    note_anchor: None,
                    note_view: None,
                    theme_ref: None,
                }),
            ))
            .unwrap();
        let mut receipts = BoardReceiptStore::open_in_memory().unwrap();
        for (hash, at) in [
            (&board, 10),
            (&thread, 15),
            (&post, 20),
            (&hidden_post, 25),
            (&unreadable_share, 27),
            (&superseded_post, 28),
            (&replacement_post, 29),
            (&supersede, 29),
            (&visible_reply, 30),
        ] {
            receipts.ingest(board_graph.get(hash).unwrap(), at).unwrap();
        }

        let layers = ViewLayers {
            personal_hidden: [hidden_post.clone()].into_iter().collect(),
            ..ViewLayers::default()
        };
        let view = board_graph.compose_view(&board, &layers).unwrap();
        let mut notes = NavGraph::new();
        notes
            .insert_node(Node {
                id: id(&note),
                kind: NodeKind::Note,
                created_at: 1,
                disputed: false,
            })
            .unwrap();
        let result =
            project_board_navigation(&board_graph, &receipts, &view, &layers, notes).unwrap();

        assert_eq!(result.node(&id(&board)).unwrap().kind, NodeKind::Board);
        assert_eq!(result.node(&id(&post)).unwrap().kind, NodeKind::Post);
        assert_eq!(
            result.node(&id(&visible_reply)).unwrap().kind,
            NodeKind::Reply
        );
        assert!(result.node(&id(&hidden_post)).is_none());
        assert_eq!(
            result.node(&id(&unreadable_share)).unwrap().kind,
            NodeKind::Post
        );
        assert!(result.node(&id(&superseded_post)).is_none());
        assert_eq!(
            result.node(&id(&replacement_post)).unwrap().kind,
            NodeKind::Post
        );
        assert!(result.node(&id(&hidden_note)).is_none());
        assert_eq!(result.node_count(), 7); // note, board, visible posts, reply, actor
        assert_eq!(result.edge_count(), 9); // denied share and hidden ancestry add no edge
    }

    #[test]
    fn refuses_a_stale_composed_view() {
        let key = SigningKey::from_bytes(&[18; 32]);
        let mut graph = BoardGraph::default();
        let board = graph
            .insert(signed(
                &key,
                BoardObject::Board(Board {
                    board_id: "stale-view".to_owned(),
                    forked_from: None,
                    theme_ref: None,
                    foreign_theme_mode: None,
                }),
            ))
            .unwrap();
        let mut receipts = BoardReceiptStore::open_in_memory().unwrap();
        receipts.ingest(graph.get(&board).unwrap(), 10).unwrap();
        let view = graph.compose_view(&board, &ViewLayers::default()).unwrap();
        let layers = ViewLayers {
            host_hidden: [board.clone()].into_iter().collect(),
            ..ViewLayers::default()
        };

        assert!(
            project_board_navigation(&graph, &receipts, &view, &layers, NavGraph::new()).is_err()
        );
    }
}
