//! `id nav`: walk a graph with the native navigation API (#7612).
//!
//! The graph is a snapshot file (`--graph`) or, without one, the note graph
//! this node's event store projects ([`LocalEvents::note_navigation`]).
//! The command hands the request to [`navigation_wire::execute`] and
//! prints the answer. It holds no query code of its own: the record's
//! parity rule (#5831 Decision 3) is that every surface runs the one
//! executor. `id mcp serve --nav` serves the same answers as the
//! agent surface ([`EventStoreNav`]).

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

use id_caps::mcp_gateway::McpNavSource;
use id_core::graph::navigation::{Bounds, NavGraph};
use id_core::graph::navigation_wire::{self, NavSnapshotEnvelope, WireGraph, WireResponse};
use id_events::local_events::LocalEvents;

use crate::cli::{NavArgs, NavExportArgs};
use crate::commands::doc::open_events;

/// Reads a graph snapshot file.
///
/// # Errors
///
/// When the file cannot be read or is not a snapshot.
pub fn read_graph(path: &Path) -> anyhow::Result<WireGraph> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading graph snapshot {}", path.display()))?;
    serde_json::from_str(&text)
        .with_context(|| format!("parsing graph snapshot {}", path.display()))
}

/// The answer `id nav` gives for these arguments over this snapshot.
///
/// # Errors
///
/// When the snapshot does not build into a typed graph.
pub fn nav_answer(graph: &WireGraph, args: &NavArgs) -> anyhow::Result<WireResponse> {
    let built = graph.build().context("building the typed graph")?;
    Ok(navigation_wire::execute(
        &built,
        &args.to_request(),
        &|id| graph.can_see(id),
        &Bounds::default(),
    ))
}

/// The answer `id nav` gives for these arguments over the note graph of
/// `events`. The projection holds only what this node may see, so the
/// executor's own visibility check admits every node in it.
///
/// # Errors
///
/// When the store cannot be read or its note graph cannot be projected.
pub fn store_answer(events: &LocalEvents, args: &NavArgs) -> anyhow::Result<WireResponse> {
    Ok(graph_answer(&events.note_navigation()?, args))
}

/// The answer `id nav` gives for these arguments over an already
/// authorized graph: every node in it is one this node may see.
#[must_use]
pub fn graph_answer(graph: &NavGraph, args: &NavArgs) -> WireResponse {
    navigation_wire::execute(graph, &args.to_request(), &|_| true, &Bounds::default())
}

/// What a host adds to the note graph before a navigation request runs:
/// the `id` binary's board adapter adds a board's composed view.
pub type NavExtend = Box<dyn Fn(NavGraph) -> anyhow::Result<NavGraph>>;

/// The snapshot envelope (#32882) over the note graph of `events`:
/// the projection [`LocalEvents::note_navigation`] makes, in the wire
/// form another surface rebuilds with [`WireGraph::build`], stamped
/// with the current time. The projection is the visibility filter, so
/// the envelope's hidden set is empty, exactly as [`store_answer`]
/// admits every node the projection holds.
///
/// # Errors
///
/// When the store's note graph cannot be projected.
pub fn snapshot_of(events: &LocalEvents) -> anyhow::Result<NavSnapshotEnvelope> {
    let exported_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    Ok(NavSnapshotEnvelope::new(
        WireGraph::from_graph(&events.note_navigation()?),
        exported_at,
    ))
}

/// Runs `id nav-export`: writes this node's nav snapshot envelope as
/// JSON to `--out`, or to stdout without one.
///
/// # Errors
///
/// When the store cannot be read, its note graph cannot be projected,
/// or the output cannot be written.
pub async fn cmd_nav_export(
    event_store: Option<PathBuf>,
    args: &NavExportArgs,
) -> anyhow::Result<()> {
    let events = open_events(event_store).await?;
    let envelope = snapshot_of(&events)?;
    let text = serde_json::to_string(&envelope).context("serializing the snapshot envelope")?;
    match &args.out {
        Some(path) => {
            std::fs::write(path, format!("{text}\n"))
                .with_context(|| format!("writing the snapshot to {}", path.display()))?;
        }
        None => println!("{text}"),
    }
    Ok(())
}

/// The agent surface's graph (#7612): this node's note graph, projected
/// fresh for every tool call, so an agent walks exactly what `id nav`
/// walks over the same store.
pub struct EventStoreNav {
    events: LocalEvents,
    extend: Option<NavExtend>,
}

impl EventStoreNav {
    /// Serve the note graph of `events`.
    #[must_use]
    pub const fn new(events: LocalEvents) -> Self {
        Self {
            events,
            extend: None,
        }
    }

    /// Serve the note graph of `events` with what `extend` adds, run
    /// again for every call so each call reads one fresh snapshot.
    #[must_use]
    pub fn with_extend(events: LocalEvents, extend: NavExtend) -> Self {
        Self {
            events,
            extend: Some(extend),
        }
    }
}

impl std::fmt::Debug for EventStoreNav {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventStoreNav").finish_non_exhaustive()
    }
}

impl McpNavSource for EventStoreNav {
    fn graph(&self) -> Result<NavGraph, String> {
        let notes = self
            .events
            .note_navigation()
            .map_err(|e| format!("projecting the note graph: {e:#}"))?;
        match &self.extend {
            Some(extend) => extend(notes).map_err(|e| format!("adding the board view: {e:#}")),
            None => Ok(notes),
        }
    }
}

/// Runs `id nav`.
///
/// This crate has no board store, so `--board-store` is refused here; the
/// `id` binary runs [`cmd_nav_with`] with its board adapter instead.
///
/// # Errors
///
/// When the snapshot or the event store cannot be read, the graph cannot
/// be built, `--board-store` is given, or the answer is a refusal (after
/// printing it).
pub async fn cmd_nav(event_store: Option<PathBuf>, args: &NavArgs) -> anyhow::Result<()> {
    if args.board_store.is_some() {
        bail!("--board-store needs the board adapter of the id binary");
    }
    cmd_nav_with(event_store, args, |notes, _| Ok(notes)).await
}

/// Runs `id nav`, letting `extend` add to the event store's note graph
/// before the request runs. The `id` binary passes its board adapter, so
/// `--board-store` boards join the graph the one executor walks.
///
/// # Errors
///
/// As [`cmd_nav`], and whatever `extend` returns.
pub async fn cmd_nav_with<F>(
    event_store: Option<PathBuf>,
    args: &NavArgs,
    extend: F,
) -> anyhow::Result<()>
where
    F: FnOnce(NavGraph, &NavArgs) -> anyhow::Result<NavGraph>,
{
    let answer = match &args.graph {
        Some(path) => nav_answer(&read_graph(path)?, args)?,
        None => {
            let notes = open_events(event_store).await?.note_navigation()?;
            graph_answer(&extend(notes, args)?, args)
        }
    };
    if args.json {
        println!("{}", navigation_wire::to_json(&answer));
    } else {
        println!("{}", navigation_wire::render_text(&answer));
    }
    if let WireResponse::Error { message, .. } = &answer {
        bail!("{message}");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    //! Oracle: the #5831 decision record, Decision 3 (semantic parity).
    //! The same operation suite runs through the CLI arguments and the
    //! JSON API over one fixture graph, and the answers must be equal.

    use clap::Parser;

    use id_core::graph::navigation::NodeId;

    use super::*;
    use crate::cli::{Cli, Command};

    const FIXTURE: &str = r#"{
        "nodes": [
            {"id": "note", "kind": "note", "created_at": 1},
            {"id": "board", "kind": "board", "created_at": 2},
            {"id": "post", "kind": "post", "created_at": 3},
            {"id": "reply", "kind": "reply", "created_at": 4},
            {"id": "v2", "kind": "version", "created_at": 6},
            {"id": "fork", "kind": "fork", "created_at": 7},
            {"id": "alice", "kind": "actor", "created_at": 0},
            {"id": "secret", "kind": "note", "created_at": 8}
        ],
        "edges": [
            {"kind": "shared-as", "from": "note", "to": "post", "created_at": 10},
            {"kind": "contains", "from": "board", "to": "post", "created_at": 11},
            {"kind": "contains", "from": "post", "to": "reply", "created_at": 12},
            {"kind": "anchored-to", "from": "reply", "to": "note", "created_at": 13},
            {"kind": "edited-as", "from": "note", "to": "v2", "created_at": 14},
            {"kind": "forked-from", "from": "fork", "to": "note", "created_at": 15},
            {"kind": "authored-by", "from": "note", "to": "alice", "created_at": 16},
            {"kind": "references", "from": "secret", "to": "note", "created_at": 17}
        ],
        "hidden": ["secret"]
    }"#;

    /// Parses on a 32 MiB-stack thread. Building and matching the full
    /// `Cli` tree overflows the 2 MiB stack a test thread gets by
    /// default (#20645); `cli::tests` uses the same workaround for its
    /// parse tests.
    fn parse_cli(full: &[&str]) -> Cli {
        let owned: Vec<String> = full.iter().map(ToString::to_string).collect();
        std::thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn(move || Cli::parse_from(owned.iter().map(String::as_str)))
            .unwrap()
            .join()
            .unwrap()
    }

    /// [`parse_cli`], for argv that must be refused.
    fn try_parse_cli(full: &[&str]) -> Result<Cli, clap::Error> {
        let owned: Vec<String> = full.iter().map(ToString::to_string).collect();
        std::thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn(move || Cli::try_parse_from(owned.iter().map(String::as_str)))
            .unwrap()
            .join()
            .unwrap()
    }

    fn parse(argv: &[&str]) -> NavArgs {
        let mut full = vec!["id", "nav"];
        full.extend_from_slice(argv);
        full.extend_from_slice(&["--graph", "fixture.json"]);
        match parse_cli(&full).command {
            Some(Command::Nav(nav)) => nav,
            other => panic!("expected nav, got {other:?}"),
        }
    }

    #[test]
    fn the_cli_and_the_api_give_the_same_answers() {
        let graph: WireGraph = serde_json::from_str(FIXTURE).unwrap();
        let built = graph.build().unwrap();
        let can_see = |id: &NodeId| graph.can_see(id);
        let suite: [&[&str]; 8] = [
            &["neighbors", "note"],
            &[
                "neighbors",
                "note",
                "--edge",
                "shared-as",
                "--direction",
                "out",
            ],
            &["neighbors", "note", "--page-size", "2"],
            &["backlinks", "note"],
            &["threads", "note"],
            &["history", "note"],
            &["path", "fork", "--to", "reply"],
            &["neighbors", "secret"],
        ];
        for argv in suite {
            let args = parse(argv);
            let via_cli = nav_answer(&graph, &args).unwrap();
            let request_json = serde_json::to_string(&args.to_request()).unwrap();
            let via_api: WireResponse = serde_json::from_str(&navigation_wire::execute_json(
                &built,
                &request_json,
                &can_see,
                &Bounds::default(),
            ))
            .unwrap();
            assert_eq!(via_cli, via_api, "{argv:?}");
        }
    }

    /// Parses `id nav` with no `--graph`, so it walks the event store.
    fn parse_store(argv: &[&str]) -> NavArgs {
        let mut full = vec!["id", "nav"];
        full.extend_from_slice(argv);
        match parse_cli(&full).command {
            Some(Command::Nav(nav)) => nav,
            other => panic!("expected nav, got {other:?}"),
        }
    }

    #[test]
    fn without_a_snapshot_the_cli_walks_the_store_note_graph() {
        let dir = tempfile::tempdir().unwrap();
        let mut events =
            LocalEvents::open(dir.path(), p2panda_core::SigningKey::from_bytes(&[3; 32])).unwrap();
        let source = events.create_note("text/markdown", b"source").unwrap();
        let target = events.create_note("text/markdown", b"target").unwrap();
        events
            .link_note(source, source, target, "[[target]]", None)
            .unwrap();

        let args = parse_store(&["backlinks", &target.to_hex()]);
        assert!(args.graph.is_none());
        let via_cli = store_answer(&events, &args).unwrap();
        let WireResponse::Page { items, .. } = &via_cli else {
            panic!("expected a page, got {via_cli:?}");
        };
        assert_eq!(items.len(), 1);
        assert!(navigation_wire::to_json(&via_cli).contains(&source.to_hex()));

        // The API over the same projection gives the same answer (Decision 3).
        let request_json = serde_json::to_string(&args.to_request()).unwrap();
        let via_api: WireResponse = serde_json::from_str(&navigation_wire::execute_json(
            &events.note_navigation().unwrap(),
            &request_json,
            &|_| true,
            &Bounds::default(),
        ))
        .unwrap();
        assert_eq!(via_cli, via_api);
    }

    /// Oracle: the #5831 record, Decision 3, over the #32882 snapshot
    /// path — the exported envelope, rebuilt, answers exactly as the
    /// live store projection does, so the hosted executor walking the
    /// synced snapshot walks the same graph as this node.
    #[test]
    fn the_exported_snapshot_answers_as_the_store_does() {
        let dir = tempfile::tempdir().unwrap();
        let mut events =
            LocalEvents::open(dir.path(), p2panda_core::SigningKey::from_bytes(&[7; 32])).unwrap();
        let source = events.create_note("text/markdown", b"source").unwrap();
        let target = events.create_note("text/markdown", b"target").unwrap();
        events
            .link_note(source, source, target, "[[target]]", None)
            .unwrap();
        let (source, target) = (source.to_hex(), target.to_hex());

        let envelope = snapshot_of(&events).unwrap();
        assert_eq!(
            envelope.snapshot_version,
            id_core::graph::navigation_wire::NAV_SNAPSHOT_VERSION
        );
        // The envelope survives its own JSON form, as the sync carries it.
        let carried: NavSnapshotEnvelope =
            serde_json::from_str(&serde_json::to_string(&envelope).unwrap()).unwrap();
        assert_eq!(carried, envelope);
        assert!(carried.graph.hidden.is_empty());

        let suite: [Vec<&str>; 4] = [
            vec!["backlinks", &target],
            vec!["neighbors", &source],
            vec!["history", &source],
            vec!["neighbors", "nowhere"],
        ];
        for argv in suite {
            let args = parse_store(&argv);
            let via_store = store_answer(&events, &args).unwrap();
            let via_snapshot = nav_answer(&carried.graph, &args).unwrap();
            assert_eq!(via_store, via_snapshot, "{argv:?}");
        }
    }

    /// Oracle: the #5831 record, Decision 3. Over one event store, the
    /// agent surface (`id mcp serve --nav`) answers every request with
    /// the JSON `id nav --json` prints.
    #[test]
    fn the_agent_surface_answers_as_the_cli_does_over_the_store() {
        use id_caps::mcp_attach::{McpAttachRegistry, RemovabilityPolicy};
        use id_caps::mcp_gateway::{McpGateway, NAV_TOOL};
        use serde_json::{Value, json};

        use crate::commands::mcp::stdio::{StdioEndpointClient, StdioEndpoints};

        let dir = tempfile::tempdir().unwrap();
        let mut events =
            LocalEvents::open(dir.path(), p2panda_core::SigningKey::from_bytes(&[5; 32])).unwrap();
        let source = events.create_note("text/markdown", b"source").unwrap();
        let target = events.create_note("text/markdown", b"target").unwrap();
        events
            .link_note(source, source, target, "[[target]]", None)
            .unwrap();
        let (source, target) = (source.to_hex(), target.to_hex());
        let suite: [Vec<&str>; 5] = [
            vec!["backlinks", &target],
            vec!["neighbors", &source],
            vec!["neighbors", &source, "--page-size", "1"],
            vec!["history", &source],
            vec!["neighbors", "nowhere"],
        ];
        let expected: Vec<(Value, String)> = suite
            .iter()
            .map(|argv| {
                let args = parse_store(argv);
                let request = serde_json::to_value(args.to_request()).unwrap();
                let via_cli = navigation_wire::to_json(&store_answer(&events, &args).unwrap());
                (request, via_cli)
            })
            .collect();

        let endpoints = StdioEndpoints::parse(Vec::<String>::new()).unwrap();
        let mut gateway = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(endpoints.clone()),
            Box::new(StdioEndpointClient::new(endpoints)),
            false,
        )
        .with_navigation(Box::new(EventStoreNav::new(events)));
        for (request, via_cli) in expected {
            let line = json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": NAV_TOOL, "arguments": request },
            });
            let reply = gateway.handle_line(&line.to_string()).unwrap();
            assert_eq!(
                reply["result"]["content"][0]["text"].as_str(),
                Some(via_cli.as_str()),
                "{request}"
            );
        }
    }

    #[test]
    fn a_cli_cursor_walk_resumes_where_the_page_ended() {
        let graph: WireGraph = serde_json::from_str(FIXTURE).unwrap();
        let mut args = parse(&["neighbors", "note", "--page-size", "2"]);
        let mut seen = Vec::new();
        loop {
            let WireResponse::Page { items, next, .. } = nav_answer(&graph, &args).unwrap() else {
                panic!("expected a page");
            };
            seen.extend(items);
            match next {
                Some(cursor) => args.cursor = Some(cursor),
                None => break,
            }
        }
        let whole = parse(&["neighbors", "note"]);
        let WireResponse::Page { items, .. } = nav_answer(&graph, &whole).unwrap() else {
            panic!("expected a page");
        };
        assert_eq!(seen, items);
    }

    #[test]
    fn repeated_edge_flags_become_one_filter() {
        let args = parse(&[
            "neighbors",
            "note",
            "--edge",
            "contains",
            "--edge",
            "edited-as",
        ]);
        assert_eq!(
            args.to_request().edge_kinds,
            Some(vec![String::from("contains"), String::from("edited-as")])
        );
    }

    #[test]
    fn board_store_flags_hang_together() {
        let hash = "a".repeat(64);
        let args = parse_store(&[
            "neighbors",
            &hash,
            "--board-store",
            "boards.sqlite",
            "--board",
            &hash,
            "--hide",
            &hash,
            "--mute",
            "ab",
        ]);
        assert_eq!(args.board_store, Some(PathBuf::from("boards.sqlite")));
        assert_eq!(args.board.as_deref(), Some(hash.as_str()));
        assert_eq!(args.hide, vec![hash.clone()]);
        assert_eq!(args.mute, vec![String::from("ab")]);
        // The board flags change which graph is walked, never the request.
        assert_eq!(
            args.to_request(),
            parse_store(&["neighbors", &hash]).to_request()
        );

        let refused: [&[&str]; 4] = [
            &["neighbors", "x", "--board-store", "boards.sqlite"],
            &["neighbors", "x", "--board", &hash],
            &["neighbors", "x", "--hide", &hash],
            &[
                "neighbors",
                "x",
                "--graph",
                "g.json",
                "--board-store",
                "boards.sqlite",
                "--board",
                &hash,
            ],
        ];
        for argv in refused {
            let mut full = vec!["id", "nav"];
            full.extend_from_slice(argv);
            assert!(try_parse_cli(&full).is_err(), "{argv:?}");
        }
    }

    #[tokio::test]
    async fn this_crate_refuses_a_board_store_it_cannot_read() {
        let hash = "a".repeat(64);
        let args = parse_store(&[
            "neighbors",
            &hash,
            "--board-store",
            "boards.sqlite",
            "--board",
            &hash,
        ]);
        let error = cmd_nav(None, &args).await.unwrap_err();
        assert!(format!("{error:#}").contains("--board-store"), "{error:#}");
    }
}
