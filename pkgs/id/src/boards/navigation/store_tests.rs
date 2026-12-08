//! Oracle: `id nav --board-store` walks the same graph as the in-memory
//! projection of the same signed records and receipts. Receipt order may
//! put a reply before its parent; a record whose references never
//! arrived stays out; the viewer's personal layer still applies.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::graph::navigation::Bounds;
use id_core::graph::navigation_wire::{self, WireOp, WireRequest, WireResponse};

use super::*;
use crate::boards::{Board, Post, SignedBoardObject, Thread};

fn signed(key: &SigningKey, object: BoardObject) -> SignedBoardObject {
    SignedBoardObject::sign(key, 1, "", object).unwrap()
}

fn post(
    board: &ArtifactHash,
    thread: &ArtifactHash,
    parent: Option<&ArtifactHash>,
    body: &str,
) -> BoardObject {
    BoardObject::Post(Post {
        board: board.clone(),
        thread: thread.clone(),
        parent_post: parent.cloned(),
        body: body.to_owned(),
        attachments: Vec::new(),
        embed_ref: None,
        note_ref: None,
        note_anchor: None,
        note_view: None,
        theme_ref: None,
    })
}

fn ask(graph: &NavGraph, op: WireOp, target: &ArtifactHash) -> WireResponse {
    navigation_wire::execute(
        graph,
        &WireRequest::new(op, target.as_str().to_owned()),
        &|_| true,
        &Bounds::default(),
    )
}

#[test]
fn the_store_walk_matches_the_in_memory_projection() {
    let key = SigningKey::from_bytes(&[23; 32]);
    let mut graph = BoardGraph::default();
    let board = graph
        .insert(signed(
            &key,
            BoardObject::Board(Board {
                board_id: "store-walk".to_owned(),
                forked_from: None,
                theme_ref: None,
                foreign_theme_mode: None,
            }),
        ))
        .unwrap();
    let thread = graph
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
    let root = graph
        .insert(signed(&key, post(&board, &thread, None, "root post")))
        .unwrap();
    let reply = graph
        .insert(signed(&key, post(&board, &thread, Some(&root), "reply")))
        .unwrap();
    let hidden = graph
        .insert(signed(&key, post(&board, &thread, None, "hidden by me")))
        .unwrap();

    // A post in a thread this store never received: it verifies, so the
    // store keeps it, but the graph cannot accept it.
    let missing_thread = signed(
        &key,
        BoardObject::Thread(Thread {
            board: board.clone(),
            forum_ref: None,
            rules_ref: None,
            title: "never stored".to_owned(),
        }),
    )
    .hash()
    .unwrap();
    let orphan = signed(&key, post(&board, &missing_thread, None, "orphan"));
    let orphan_hash = orphan.hash().unwrap();

    // The reply's receipt is the earliest, before its parent and board.
    let order = [
        (&reply, 5),
        (&board, 10),
        (&thread, 15),
        (&root, 20),
        (&hidden, 25),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boards.sqlite");
    let mut memory = BoardReceiptStore::open_in_memory().unwrap();
    {
        let mut durable = BoardReceiptStore::open(&path).unwrap();
        for (hash, at) in order {
            let record = graph.get(hash).unwrap();
            durable.ingest(record, at).unwrap();
            memory.ingest(record, at).unwrap();
        }
        durable.ingest(&orphan, 30).unwrap();
    }

    let (rebuilt, left_out) =
        rebuild_board_graph(&BoardReceiptStore::open(&path).unwrap()).unwrap();
    assert_eq!(left_out, 1, "only the orphan stays out");
    assert!(rebuilt.get(&orphan_hash).is_none());
    assert!(rebuilt.get(&reply).is_some());

    let request = BoardNavRequest {
        board: board.to_string(),
        hide: vec![hidden.to_string()],
        mute: Vec::new(),
    };
    let walked = navigate_board_store(NavGraph::new(), &path, &request).unwrap();

    let layers = ViewLayers {
        personal_hidden: [hidden.clone()].into_iter().collect(),
        ..ViewLayers::default()
    };
    let view = graph.compose_view(&board, &layers).unwrap();
    let expected =
        project_board_navigation(&graph, &memory, &view, &layers, NavGraph::new()).unwrap();

    assert_eq!(walked.node_count(), expected.node_count());
    assert_eq!(walked.edge_count(), expected.edge_count());
    for target in [&board, &root, &reply] {
        for op in [
            WireOp::Neighbors,
            WireOp::Backlinks,
            WireOp::ThreadsForObject,
        ] {
            assert_eq!(
                ask(&walked, op, target),
                ask(&expected, op, target),
                "{op:?} {target}"
            );
        }
    }
    assert_eq!(
        walked.node(&NodeId::new(reply.as_str())).unwrap().kind,
        NodeKind::Reply
    );
    assert!(walked.node(&NodeId::new(hidden.as_str())).is_none());
    assert!(walked.node(&NodeId::new(orphan_hash.as_str())).is_none());
}

#[test]
fn the_store_walk_refuses_what_it_cannot_honour() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boards.sqlite");
    let request = BoardNavRequest {
        board: "a".repeat(64),
        ..BoardNavRequest::default()
    };

    // No store at the path: refused, and no store is created.
    assert!(navigate_board_store(NavGraph::new(), &path, &request).is_err());
    assert!(!path.exists());

    drop(BoardReceiptStore::open(&path).unwrap());
    // A board the store does not hold.
    assert!(navigate_board_store(NavGraph::new(), &path, &request).is_err());
    // Hashes that are not canonical.
    for bad in [
        BoardNavRequest {
            board: "not-a-hash".to_owned(),
            ..BoardNavRequest::default()
        },
        BoardNavRequest {
            hide: vec!["ABC".to_owned()],
            ..request.clone()
        },
    ] {
        assert!(navigate_board_store(NavGraph::new(), &path, &bad).is_err());
    }
}

#[test]
fn the_agent_tool_walks_the_board_store_as_the_cli_does() {
    use id_caps::mcp_attach::{McpAttachRegistry, RemovabilityPolicy};
    use id_caps::mcp_gateway::{McpGateway, NAV_TOOL};
    use serde_json::json;

    use crate::commands::nav::EventStoreNav;
    use crate::commands::mcp::stdio::{StdioEndpointClient, StdioEndpoints};
    use crate::local_events::LocalEvents;

    let key = SigningKey::from_bytes(&[29; 32]);
    let mut graph = BoardGraph::default();
    let board = graph
        .insert(signed(
            &key,
            BoardObject::Board(Board {
                board_id: "agent-walk".to_owned(),
                forked_from: None,
                theme_ref: None,
                foreign_theme_mode: None,
            }),
        ))
        .unwrap();
    let thread = graph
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
    let root = graph
        .insert(signed(&key, post(&board, &thread, None, "root post")))
        .unwrap();
    let hidden = graph
        .insert(signed(&key, post(&board, &thread, None, "hidden by me")))
        .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boards.sqlite");
    {
        let mut durable = BoardReceiptStore::open(&path).unwrap();
        for (at, hash) in [&board, &thread, &root, &hidden].into_iter().enumerate() {
            durable
                .ingest(graph.get(hash).unwrap(), u64::try_from(at).unwrap())
                .unwrap();
        }
    }
    let mut events = LocalEvents::open(
        &dir.path().join("events"),
        p2panda_core::SigningKey::from_bytes(&[5; 32]),
    )
    .unwrap();
    let note = events.create_note("text/markdown", b"a note").unwrap();

    let request = BoardNavRequest {
        board: board.to_string(),
        hide: vec![hidden.to_string()],
        mute: Vec::new(),
    };
    let walked = navigate_board_store(events.note_navigation().unwrap(), &path, &request).unwrap();
    let note = ArtifactHash::new(note.to_hex()).unwrap();

    let endpoints = StdioEndpoints::parse(Vec::<String>::new()).unwrap();
    let store = path.clone();
    let mut gateway = McpGateway::new(
        McpAttachRegistry::new(RemovabilityPolicy::default()),
        Box::new(endpoints.clone()),
        Box::new(StdioEndpointClient::new(endpoints)),
        false,
    )
    .with_navigation(Box::new(EventStoreNav::with_extend(
        events,
        Box::new(move |notes| navigate_board_store(notes, &store, &request)),
    )));
    for target in [&board, &thread, &root, &hidden, &note] {
        for op in [
            WireOp::Neighbors,
            WireOp::Backlinks,
            WireOp::ThreadsForObject,
        ] {
            let wire = WireRequest::new(op, target.as_str().to_owned());
            let line = json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": NAV_TOOL, "arguments": wire },
            });
            let reply = gateway.handle_line(&line.to_string()).unwrap();
            assert_eq!(
                reply["result"]["content"][0]["text"].as_str(),
                Some(navigation_wire::to_json(&ask(&walked, op, target)).as_str()),
                "{op:?} {target}"
            );
        }
    }
    // The board's root answers through the tool, and the hidden post does not.
    let line = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": NAV_TOOL, "arguments": WireRequest::new(WireOp::Neighbors, board.as_str().to_owned()) },
    });
    let reply = gateway.handle_line(&line.to_string()).unwrap();
    assert_eq!(reply["result"]["isError"], json!(false));
    assert!(walked.node(&NodeId::new(hidden.as_str())).is_none());

    // A store that went away is an answer, not a crash.
    std::fs::remove_file(&path).unwrap();
    let reply = gateway.handle_line(&line.to_string()).unwrap();
    assert_eq!(reply["result"]["isError"], json!(true));
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("adding the board view")
    );
}
