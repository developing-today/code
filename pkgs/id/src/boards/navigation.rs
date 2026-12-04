//! Board navigation projection (#19710, projection slice of #19603).
//!
//! Projects a caller-composed [`BoardView`] into the canonical
//! navigation snapshot ([`NavGraph`]), alongside the note projection
//! in `id_store::note_navigation`. The mapping is the #19603 design
//! (doc/2026-12-04_design_id-board-navigation-receipts.md §2) under
//! the #19565 relationship/visibility contract:
//!
//! - The board root is a `board` node; a root post is a `post` node;
//!   a post with a signed `parent_post` is a `reply` node, whether or
//!   not that parent is currently visible. Internal thread/forum
//!   records get no node. Node identity is the accepted artifact
//!   hash, and node/edge times are the object's first durable receipt
//!   (the [`super::receipts::BoardReceiptStore`] ordering: first
//!   receipt, canonical ID tie-break) — never signer clocks.
//! - `Contains` runs board → root post and root post → reply, taken
//!   only from [`BoardGraph::visible_containment`] within the
//!   caller-composed view: a reply whose parent chain is not active
//!   and fully visible keeps its node but gets no containment edge,
//!   and is never reclassified as a root post or linked across an
//!   invisible ancestor.
//! - `AuthoredBy` runs from each post to its signer's `actor` node.
//! - `SharedAs` runs note → post for a post's signed `note_ref` only
//!   when the caller resolves the reference in the authorized
//!   snapshot (`note_target`); an unreadable or unresolved share
//!   contributes no edge and exposes no identifier.
//! - `AnchoredTo` runs reply → note version for a reply's signed
//!   `note_anchor` only when the caller resolves the exact pinned
//!   version (`anchor_target`). A passage anchor is omitted: the v1
//!   graph has no representation for its selector, and the design
//!   forbids falling back to the current revision. An anchor on a
//!   root post is valid board data but has no v1 edge; it is omitted
//!   without failing the projection.
//!
//! Hidden endpoints are never inserted: the view's `objects` are the
//! only board objects read, so a hidden post, branch or note leaves
//! no node, edge, or ordering trace in the snapshot.

use id_core::graph::navigation::{Edge, EdgeKind, NavGraph, Node, NodeId, NodeKind};

use super::*;

/// One note-side endpoint a caller resolved in the authorized
/// snapshot: the navigation node a `SharedAs` or `AnchoredTo` edge
/// may point at. `kind` is [`NodeKind::Note`] for a whole note or
/// [`NodeKind::Version`] for one pinned revision; `created_at` is
/// the endpoint's own first durable receipt, supplied by the caller
/// because the note store is its receipt authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardNoteTarget {
    /// The endpoint's navigation ID (the note projection's
    /// conventions: bare hex for a note, `version:<hex>` for a
    /// revision).
    pub id: NodeId,
    /// The endpoint's node kind: a note or one of its versions.
    pub kind: NodeKind,
    /// The endpoint's first durable receipt time.
    pub created_at: u64,
}

/// Project the caller-composed `view` of a board into a navigation
/// snapshot.
///
/// `receipt_at` resolves a board object's hash to its first durable
/// receipt (see [`super::receipts::BoardReceiptStore`]); every
/// projected object must have one. `note_target` resolves a post's
/// signed [`NoteRef`] to the note endpoint visible in the authorized
/// snapshot, and `anchor_target` resolves a reply's signed
/// [`NoteAnchor`] to its exact pinned version endpoint; either
/// returning `None` omits that edge without exposing the reference.
///
/// # Errors
///
/// Returns an error if the view cannot be read from `graph`, a
/// projected object has no first durable receipt, a note target
/// names a node kind other than a note or a version, or the
/// canonical graph refuses a projected relation.
pub fn project_board_navigation(
    graph: &BoardGraph,
    view: &BoardView,
    layers: &ViewLayers,
    receipt_at: &dyn Fn(&ArtifactHash) -> Option<u64>,
    note_target: &dyn Fn(&NoteRef) -> Option<BoardNoteTarget>,
    anchor_target: &dyn Fn(&NoteAnchor) -> Option<BoardNoteTarget>,
) -> Result<NavGraph> {
    let receipt = |hash: &ArtifactHash| -> Result<u64> {
        receipt_at(hash).with_context(|| {
            format!(
                "board object {} has no first durable receipt",
                hash.as_str()
            )
        })
    };

    let mut nav = NavGraph::new();
    let board_time = receipt(&view.board)?;
    nav.insert_node(Node {
        id: board_node_id(&view.board),
        kind: NodeKind::Board,
        created_at: board_time,
    })
    .map_err(graph_refusal)?;

    // Visible posts of this board, in the view's deterministic order.
    let mut posts: Vec<(&ArtifactHash, &SignedBoardObject, &Post)> = Vec::new();
    for hash in &view.objects {
        let Some(object) = graph.get(hash) else {
            continue;
        };
        if let BoardObject::Post(post) = &object.object {
            if post.board == view.board {
                posts.push((hash, object, post));
            }
        }
    }

    let mut actor_times: BTreeMap<String, u64> = BTreeMap::new();
    for (hash, object, post) in &posts {
        let created_at = receipt(hash)?;
        actor_times
            .entry(object.artifact.author.clone())
            .and_modify(|earliest| *earliest = (*earliest).min(created_at))
            .or_insert(created_at);
        nav.insert_node(Node {
            id: board_node_id(hash),
            kind: if post.parent_post.is_some() {
                NodeKind::Reply
            } else {
                NodeKind::Post
            },
            created_at,
        })
        .map_err(graph_refusal)?;
    }
    for (author, created_at) in &actor_times {
        nav.insert_node(Node {
            id: actor_node_id(author),
            kind: NodeKind::Actor,
            created_at: *created_at,
        })
        .map_err(graph_refusal)?;
    }

    let mut insert_note_target = |nav: &mut NavGraph, target: &BoardNoteTarget| -> Result<()> {
        ensure!(
            matches!(target.kind, NodeKind::Note | NodeKind::Version),
            "board note target is neither a note nor a version node"
        );
        if nav.node(&target.id).is_none() {
            nav.insert_node(Node {
                id: target.id.clone(),
                kind: target.kind,
                created_at: target.created_at,
            })
            .map_err(graph_refusal)?;
        }
        Ok(())
    };

    for (hash, object, post) in &posts {
        let created_at = receipt(hash)?;
        nav.insert_edge(Edge {
            kind: EdgeKind::AuthoredBy,
            from: board_node_id(hash),
            to: actor_node_id(&object.artifact.author),
            created_at,
        })
        .map_err(graph_refusal)?;

        if let Some(note_ref) = &post.note_ref {
            if let Some(target) = note_target(note_ref) {
                insert_note_target(&mut nav, &target)?;
                nav.insert_edge(Edge {
                    kind: EdgeKind::SharedAs,
                    from: target.id.clone(),
                    to: board_node_id(hash),
                    created_at,
                })
                .map_err(graph_refusal)?;
            }
        }

        if post.parent_post.is_some() {
            if let Some(anchor) = &post.note_anchor {
                if anchor.passage.is_none() {
                    if let Some(target) = anchor_target(anchor) {
                        insert_note_target(&mut nav, &target)?;
                        nav.insert_edge(Edge {
                            kind: EdgeKind::AnchoredTo,
                            from: board_node_id(hash),
                            to: target.id.clone(),
                            created_at,
                        })
                        .map_err(graph_refusal)?;
                    }
                }
            }
        }
    }

    for (container, member) in graph.visible_containment(&view.board, layers)? {
        if nav.node(&board_node_id(&member)).is_none() {
            continue;
        }
        nav.insert_edge(Edge {
            kind: EdgeKind::Contains,
            from: board_node_id(&container),
            to: board_node_id(&member),
            created_at: receipt(&member)?,
        })
        .map_err(graph_refusal)?;
    }

    Ok(nav)
}

/// The navigation ID of a board object: its accepted artifact hash,
/// the same convention the note projection uses for notes.
fn board_node_id(hash: &ArtifactHash) -> NodeId {
    NodeId::new(hash.as_str())
}

/// The canonical graph's refusal, as this module's error type
/// (mirrors `NoteGraphError::Graph` on the note side).
fn graph_refusal(error: id_core::graph::navigation::GraphError) -> anyhow::Error {
    anyhow::anyhow!("navigation graph refused a board relation: {error:?}")
}

/// The navigation ID of a post's signer, matching the note
/// projection's `actor:<hex>` convention.
fn actor_node_id(author: &str) -> NodeId {
    NodeId::new(format!("actor:{author}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use id_core::graph::navigation::{Bounds, Direction, Request, neighbors};

    use super::*;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn hash(ch: char) -> ArtifactHash {
        ArtifactHash::new(ch.to_string().repeat(64)).unwrap()
    }

    fn board_obj() -> SignedBoardObject {
        SignedBoardObject::sign(
            &key(7),
            1,
            "",
            BoardObject::Board(Board {
                board_id: "retro-games".to_owned(),
                forked_from: None,
                theme_ref: None,
                foreign_theme_mode: None,
            }),
        )
        .unwrap()
    }

    fn thread_obj(board: &ArtifactHash) -> SignedBoardObject {
        SignedBoardObject::sign(
            &key(7),
            1,
            "",
            BoardObject::Thread(Thread {
                board: board.clone(),
                forum_ref: None,
                rules_ref: None,
                title: "navigation".to_owned(),
            }),
        )
        .unwrap()
    }

    fn post_obj(
        board: &ArtifactHash,
        thread: &ArtifactHash,
        parent: Option<ArtifactHash>,
        body: &str,
    ) -> SignedBoardObject {
        SignedBoardObject::sign(
            &key(7),
            1,
            "",
            BoardObject::Post(Post {
                board: board.clone(),
                thread: thread.clone(),
                parent_post: parent,
                body: body.to_owned(),
                attachments: Vec::new(),
                embed_ref: None,
                note_ref: None,
                note_anchor: None,
                note_view: None,
                theme_ref: None,
            }),
        )
        .unwrap()
    }

    struct Fixture {
        graph: BoardGraph,
        board: ArtifactHash,
        root: ArtifactHash,
        reply: ArtifactHash,
        store: BoardReceiptStore,
    }

    /// Board + thread + root post + one reply, ingested into the
    /// receipt store in board order at 100/200/300/400 ms.
    fn fixture() -> Fixture {
        let mut store = BoardReceiptStore::open_in_memory().unwrap();
        let board = board_obj();
        let board_hash = board.hash().unwrap();
        let thread = thread_obj(&board_hash);
        let thread_hash = thread.hash().unwrap();
        let root = post_obj(&board_hash, &thread_hash, None, "root");
        let root_hash = root.hash().unwrap();
        let reply = post_obj(&board_hash, &thread_hash, Some(root_hash.clone()), "reply");
        let reply_hash = reply.hash().unwrap();
        let mut graph = BoardGraph::default();
        for (object, at) in [
            (&board, 100),
            (&thread, 200),
            (&root, 300),
            (&reply, 400),
        ] {
            graph.insert(object.clone()).unwrap();
            store.ingest(object, at).unwrap();
        }
        Fixture {
            graph,
            board: board_hash,
            root: root_hash,
            reply: reply_hash,
            store,
        }
    }

    fn no_notes(_: &NoteRef) -> Option<BoardNoteTarget> {
        None
    }

    fn no_anchors(_: &NoteAnchor) -> Option<BoardNoteTarget> {
        None
    }

    fn edges_from(
        nav: &NavGraph,
        from: &ArtifactHash,
        kind: EdgeKind,
    ) -> Vec<NodeId> {
        let page = neighbors(
            nav,
            &Request::new(board_node_id(from), 50)
                .with_edge_kinds([kind])
                .with_direction(Direction::Out),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        page.items.iter().map(|step| step.node.id.clone()).collect()
    }

    #[test]
    fn board_posts_and_replies_project_with_containment_and_authors() {
        let fixture = fixture();
        let view = fixture
            .graph
            .compose_view(&fixture.board, &ViewLayers::default())
            .unwrap();
        let receipt_at = |hash: &ArtifactHash| fixture.store.first_receipt(hash).unwrap();
        let nav = project_board_navigation(
            &fixture.graph,
            &view,
            &ViewLayers::default(),
            &receipt_at,
            &no_notes,
            &no_anchors,
        )
        .unwrap();

        // Oracle: #19603 design §2 — board, root post and reply nodes
        // only (no thread node), ordered by first durable receipt.
        assert_eq!(
            nav.node(&board_node_id(&fixture.board)).unwrap().kind,
            NodeKind::Board
        );
        assert_eq!(
            nav.node(&board_node_id(&fixture.board)).unwrap().created_at,
            100
        );
        assert_eq!(
            nav.node(&board_node_id(&fixture.root)).unwrap().kind,
            NodeKind::Post
        );
        assert_eq!(
            nav.node(&board_node_id(&fixture.reply)).unwrap().kind,
            NodeKind::Reply
        );
        assert_eq!(nav.node_count(), 4, "board + 2 posts + 1 actor");

        // Containment: board → root, root → reply.
        assert_eq!(
            edges_from(&nav, &fixture.board, EdgeKind::Contains),
            vec![board_node_id(&fixture.root)]
        );
        assert_eq!(
            edges_from(&nav, &fixture.root, EdgeKind::Contains),
            vec![board_node_id(&fixture.reply)]
        );
        // Each post is authored by its signer.
        let authors = edges_from(&nav, &fixture.root, EdgeKind::AuthoredBy);
        assert_eq!(authors.len(), 1);
        assert!(authors[0].as_str().starts_with("actor:"));
    }

    #[test]
    fn a_visible_reply_with_a_hidden_parent_keeps_its_node_but_no_containment() {
        let fixture = fixture();
        // Hide the root post at the host layer: the reply stays
        // visible in its own right but its parent chain is broken.
        let layers = ViewLayers {
            host_hidden: BTreeSet::from([fixture.root.clone()]),
            ..Default::default()
        };
        let view = fixture.graph.compose_view(&fixture.board, &layers).unwrap();
        assert!(view.objects.contains(&fixture.reply));
        assert!(!view.objects.contains(&fixture.root));
        let receipt_at = |hash: &ArtifactHash| fixture.store.first_receipt(hash).unwrap();
        let nav = project_board_navigation(
            &fixture.graph,
            &view,
            &layers,
            &receipt_at,
            &no_notes,
            &no_anchors,
        )
        .unwrap();
        let reply = nav.node(&board_node_id(&fixture.reply)).unwrap();
        assert_eq!(reply.kind, NodeKind::Reply, "never reclassified as a root post");
        assert!(edges_from(&nav, &fixture.board, EdgeKind::Contains).is_empty());
    }

    #[test]
    fn shared_and_anchored_notes_need_a_resolved_readable_target() {
        let mut store = BoardReceiptStore::open_in_memory().unwrap();
        let board = board_obj();
        let board_hash = board.hash().unwrap();
        let thread = thread_obj(&board_hash);
        let thread_hash = thread.hash().unwrap();
        let shared = SignedBoardObject::sign(
            &key(7),
            1,
            "",
            BoardObject::Post(Post {
                board: board_hash.clone(),
                thread: thread_hash.clone(),
                parent_post: None,
                body: "shares a note".to_owned(),
                attachments: Vec::new(),
                embed_ref: None,
                note_ref: Some(NoteRef {
                    object: hash('a'),
                    home_server: "https://notes.example".to_owned(),
                    pinned_version: hash('b'),
                    pinned_content_hash: hash('c'),
                    sharer: "d".repeat(64),
                }),
                note_anchor: None,
                note_view: None,
                theme_ref: None,
            }),
        )
        .unwrap();
        let shared_hash = shared.hash().unwrap();
        let anchored = SignedBoardObject::sign(
            &key(7),
            1,
            "",
            BoardObject::Post(Post {
                board: board_hash.clone(),
                thread: thread_hash.clone(),
                parent_post: Some(shared_hash.clone()),
                body: "anchored reply".to_owned(),
                attachments: Vec::new(),
                embed_ref: None,
                note_ref: None,
                note_anchor: Some(NoteAnchor {
                    object: hash('a'),
                    version: hash('b'),
                    passage: None,
                }),
                note_view: None,
                theme_ref: None,
            }),
        )
        .unwrap();
        let anchored_hash = anchored.hash().unwrap();

        let mut graph = BoardGraph::default();
        for (object, at) in [
            (&board, 100),
            (&thread, 200),
            (&shared, 300),
            (&anchored, 400),
        ] {
            graph.insert(object.clone()).unwrap();
            store.ingest(object, at).unwrap();
        }
        let view = graph.compose_view(&board_hash, &ViewLayers::default()).unwrap();
        let receipt_at = |hash: &ArtifactHash| store.first_receipt(hash).unwrap();

        // Unreadable/unresolved: neither edge appears, and no note
        // node leaks into the snapshot.
        let nav = project_board_navigation(
            &graph,
            &view,
            &ViewLayers::default(),
            &receipt_at,
            &no_notes,
            &no_anchors,
        )
        .unwrap();
        assert_eq!(nav.node_count(), 4, "board + 2 posts + 1 actor");
        assert!(
            neighbors(
                &nav,
                &Request::new(board_node_id(&shared_hash), 50)
                    .with_edge_kinds([EdgeKind::SharedAs])
                    .with_direction(Direction::In),
                &|_| true,
                &Bounds::default(),
            )
            .unwrap()
            .items
            .is_empty()
        );

        // Resolved in the authorized snapshot: the note endpoint is
        // shared-as the root post and the reply anchors to the exact
        // pinned version node.
        let note = BoardNoteTarget {
            id: NodeId::new(hash('a').as_str().to_owned()),
            kind: NodeKind::Note,
            created_at: 50,
        };
        let version = BoardNoteTarget {
            id: NodeId::new(format!("version:{}", hash('b').as_str())),
            kind: NodeKind::Version,
            created_at: 60,
        };
        let nav = project_board_navigation(
            &graph,
            &view,
            &ViewLayers::default(),
            &receipt_at,
            &|_| Some(note.clone()),
            &|_| Some(version.clone()),
        )
        .unwrap();
        let shared_as = neighbors(
            &nav,
            &Request::new(note.id.clone(), 50)
                .with_edge_kinds([EdgeKind::SharedAs])
                .with_direction(Direction::Out),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(shared_as.items.len(), 1);
        assert_eq!(shared_as.items[0].node.id, board_node_id(&shared_hash));
        assert_eq!(
            edges_from(&nav, &anchored_hash, EdgeKind::AnchoredTo),
            vec![version.id]
        );
    }
}
