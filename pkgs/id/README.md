# id

A peer-to-peer collaboration platform built with [Iroh](https://iroh.computer). Its file core stores, retrieves and shares files across a decentralized network; the same binary also ships the layers above it — signed event logs addressed as `id://` records, multiplayer worlds, the directory, groups and group encryption, the currency registry, and an optional collaborative web UI. The `id` Rust facade re-exports the workspace API at historical `id::` paths; the command layer lives in `id-cli`.

## The book

[`book/`](book/) (mdBook sources, [`book.toml`](book.toml) at this
package's root) is the complete, self-contained reference for the
platform — every command, flag, default, schema, protocol and
operational procedure, plus the programme's design archive mapped
chapter by chapter. It is published at
https://developing-today.github.io/code/id/ and builds with
`nix build .#id-docs`. Start there; this README is only the
package's front door.

## Features

- [Roc application libraries](packages/README.md) — look up a function, generate an editable app and build it for the browser, Linux terminal or ID world host. The [app development guide](book/development/app-development.md#build-an-editable-app-with-the-roc-kit) walks through the first save and restore.
- [Native portable graphs](scripts/graph/README.md#native-graph-in-the-main-id-binary) — evaluate app proposals, query connected links and share selected records and verified content with `id graph`.
- **P2P File Sharing**: Store and retrieve files using content-addressed hashes over the Iroh network
- **Named Tags**: Reference files by human-readable names instead of hashes
- **Metadata Tags**: Attach arbitrary key-value metadata to files with binary-safe keys/values and structured search syntax
- **Remote Operations**: Run commands against remote peers by node ID
- **Collaborative Editor**: Real-time multi-user text editing via WebSocket (web UI)
- **Interactive REPL**: Shell-like interface with pipes, subshells, and heredocs
- **Peer Discovery**: Gossip-based wide-area discovery and mDNS local discovery (both on by default), with opt-in mainline DHT address lookup and publishing
- **Content Modes**: Smart rendering for text, markdown, images, video, audio, and PDF
- **Themes**: Terminal-inspired UI themes (sneak, arch, mech)

## Quick Start

### With Nix (recommended)

```bash
nix develop   # Enter dev shell with all tools

# Lib variant (no web dependencies)
just build-lib
just serve-lib

# Web variant (requires Bun)
just build
just serve
```

### With Cargo

```bash
# Lib variant (no web UI): world state and sandbox execution are defaults
# (--no-default-features also removes those capabilities; it is not the web switch)
cargo build
cargo run -- serve

# Web variant (build assets first)
cd web && bun install && bun run build && cd ..
cargo build --features web
cargo run --features web -- serve --web
```

The lib/web split is the `web` feature. The default build enables
`world-state` and `sandbox-exec`; the former carries journal/replay/rendering,
and the latter adds program compilation and execution. `--no-default-features`
turns both off (the legacy `world` and `sandbox` feature names remain aliases).
Additional opt-in Cargo features in `pkgs/id/Cargo.toml` are `ssh` (SSH world
gateway), `dht` (Mainline DHT address lookup), `currency-poc-tb` (live
TigerBeetle client binding for the currency PoC, #2289),
`currency-registry-postgres` (durable currency-registry Postgres adapter), and
`postgres-profile` (opt-in V4 Postgres record-store capability profile, #10175).

## Five-minute path

Phase 12 exit criterion 1 (#12595): from an empty directory to a
running world a friend can join in under 5 minutes, one command per
step. `pkgs/id/scripts/five-minute-path.sh` runs the path and prints
the elapsed time; run it from anywhere — it creates its own run
directory, clones the repo, builds `id`, serves a world, mints an
invite, and has a second node join it:

```bash
pkgs/id/scripts/five-minute-path.sh
# ... per-step output ...
# RESULT verdict=PASS elapsed_s=123 budget_s=300 world=five-minute steps=clone=12 build=80 serve=3 invite=1 join=2 records=1 run_dir=/tmp/tmp.XXXXXX
```

The steps, one command each (the script runs exactly these):

```bash
git clone --depth 1 https://github.com/developing-today/code.git five-minute-path
cargo build --profile bootstrap -p id   # in five-minute-path/pkgs/id (disposable, unoptimized CLI; defaults keep `world-state` and `sandbox-exec` enabled)
id serve --world --world-name five-minute --data-dir host --iroh-port 17001 --no-relay --no-gossip --no-mdns
id --data-dir host id                                # the host's node id
id world invite <node> --name friend --world five-minute --addr 127.0.0.1:17001 --no-relay
id world join <node> --capability <cap> --world five-minute --addr 127.0.0.1:17001 --no-relay --command-mode --json
id world records <node> --capability <cap> --world five-minute --addr 127.0.0.1:17001 --no-relay
```

The admin token is a fresh random value passed only through
`ID_WORLD_ADMIN_TOKEN`; the guest capability travels via
`ID_WORLD_CAPABILITY`. All traffic is direct loopback, so no relay,
DHT, gossip, or mDNS is involved. `--dry-run` prints the steps without
running them; `--id-bin PATH` skips the clone and build steps (reported
as skipped in the `RESULT` line). The script exits 0 only when the
path completes under the 300-second budget. The timed result is
recorded on #12595, where the Phase 12 exit audit (#12231) can cite it.

## Usage

```bash
# Store a file
id put myfile.txt

# Retrieve a file
id get myfile.txt

# List all files
id list

# Find files by query (case-insensitive substring; no glob matching)
id find ".rs"

# Search files
id search "hello"

# View file content
id cat myfile.txt
id show myfile          # Find + cat in one step
id peek myfile          # Preview with head/tail

# Metadata tags (aliases: tag, label, link)
id tag set myfile.txt author "Jane Doe"
id tag set myfile.txt category notes
id tag list myfile.txt
id tag search author
id tag search author:Jane           # Key-value search
id tag search :important             # Value-only search
id tag search "literal:text"         # Quoted literal search
id tag del myfile.txt category

# Migrate existing files to have name/file auto-tags
id migrate-tags

# Client-only by default: the remote operations above and every
# `id world ...` subcommand are clients — they connect out to a host
# and never host or serve a world, however many world sessions they
# open. Hosting begins only through the explicit `id serve` (its SSH
# world serving is opt-in via `serve` flags). Reaching a node is not
# world authority: a valid world capability is still required for
# world operations. See "Client-only boundary" below.

# Start a server
id serve                          # CLI only
id serve --web                    # With web UI (default port 3000)
id serve --web --port 8080        # Custom port
id serve --web --ephemeral        # Ephemeral mode
id serve --web --data-dir /path   # Custom data directory
id serve --web --new              # Fresh node (new identity)

# Interactive REPL
id repl

# Remote operations (prefix with node ID)
id put <node_id> myfile.txt
id list <node_id>

# Identity and peers
id id                   # Print local node ID
id key export backup.idkey    # Export with a hidden passphrase prompt
id key import backup.idkey    # Import; existing identities require --replace
id peers                # List discovered peers
id peers --abuse        # Per-peer frame/byte abuse counters, by direction (world traffic only; empty when serving without --world)
```

## The #9106 walking skeleton, by hand

`id walk` drives the #9106 walking-skeleton path from the terminal:
one signed record at an `id://` address, held in a node's on-disk
store, synced to a second node over the federation exchange
protocol, a conflicting write, a conflict report on both nodes,
and a resolution. Each node is a directory; every command opens
its node fresh and shuts it down on the way out, so what a stage
leaves behind is read back from disk by the next one. One process
uses a node directory at a time — stop a node's `serve` before
running one-shot commands against it (an open that finds the
directory held says so, rather than waiting).

The writers are demonstration keys, derived from their names so
two terminals can play both sides without a key exchange: alice
and bob are the whole demo world, and production key management
(`id key`, `id keyset`) is a different path.

```bash
# Two nodes.
id walk init node-a --name node-a
id walk init node-b --name node-b

# 1. Write a signed record at an id:// address on A.
id walk write node-a --as alice --text "first draft"
# address: id://node-a/notes/v1/content/raw-blake3-256.82b41092…
# event:   82b41092…
# outcome: applied
ADDR=id://node-a/notes/v1/content/raw-blake3-256.82b41092…   # the full address, from the write

# B does not hold it yet — reading the address there is an error,
# not a fetch:
id walk read node-b "$ADDR"
# Error: this node does not hold the record at id://node-a/…

# 2. Serve B (it prints a peer token), and sync A to it.
id walk serve node-b
# WALK_NODE name=node-b peer=fe50e5b9…@127.0.0.1:45718
PEER=fe50e5b9…@127.0.0.1:45718                                # the full token, from the serve
id walk sync node-a --peer "$PEER"
# sent to the peer: 82b41092…
#   82b41092… -> applied

# Stop B's serve (Ctrl-C). The record B admitted while serving
# was persisted: it still reads from its address.
id walk read node-b "$ADDR"
# signer: alice
# text:   first draft

# 3. Conflicting writes: each writer follows the base record on
# their own node. (A write with no --parent follows the node's
# current heads.)
id walk write node-a --as alice --text "alice's edit"   # event: c56121b2…
id walk write node-b --as bob   --text "bob's edit"     # event: efe96df0…

# 4. Sync again; the conflict is reported on both nodes.
id walk serve node-b &   # take a fresh peer token, as above
id walk sync node-a --peer "$PEER"
id walk reports node-a
# head: c56121b2…
# head: efe96df0…
# report: 1cb9f5cd…
#   status: open
#   key:    e7bbe860…
#   base:   82b41092…
#   version: c56121b2… by alice
#   version: efe96df0… by bob
id walk reports node-b   # the same key, base and versions;
                         # the report id is B's own (7802d305…) —
                         # a report records how versions arrived
                         # at the reporting node, so ids are
                         # node-local and the key is the shared
                         # identity of the conflict

# 5. Resolve on B with a record that follows both edits, sync
# once more, and the report closes on A too.
id walk write node-b --as bob --text "both edits, merged by bob" \
    --parent c56121b2… --parent efe96df0…
# outcome: applied; resolved report 7802d305…
id walk sync node-a --peer "$PEER"
id walk reports node-a   # status: resolved by 8c2bdd30…
id walk read node-a id://node-b/notes/v1/content/raw-blake3-256.8c2bdd30…
# signer: bob
# text:   both edits, merged by bob
```

The same five steps run as suites in the nightly (registry entry
`id.rust.substrate-path`): in-process in
`crates/id-sync/tests/substrate_sync_path.rs`, between two
processes in `substrate_transport_path.rs`, and through this
command surface, against on-disk nodes with a restart between
stages, in `crates/id-cli/tests/walk_cli_path.rs`.

## Client-only boundary

Remote commands are clients: they never host a world. `id world
join`, `id world invite`, `id world records`, the other `id world ...`
subcommands and the remote `put` / `list` forms connect out to a host
node; none of them hosts a world or grants any authority on your node,
and opening additional world sessions from a client changes none of
that. There is no `--client-only` flag: no client command has a
hosting mode to switch off.

Two client subcommands do open local listeners without hosting a
world: `id world ssh-tunnel` without `--stdio` listens on a local
address (loopback by default) so an ordinary `ssh` client can reach
the host through it, and `id world mirror` runs a replica endpoint
that accepts sync connections for the replica it keeps. Neither makes
your node a world host and neither grants world authority.

Hosting starts only when you run `id serve` explicitly (SSH world
serving is a further opt-in among the `serve` flags). And connectivity
is never authority: being able to reach a node proves only which node
it is — a valid world capability, minted by the host's admin with
`id world invite`, is still required for every world operation.

## CLI Commands

| Command         | Aliases                        | Description                                                    |
| --------------- | ------------------------------ | -------------------------------------------------------------- |
| `serve`         |                                | Start server for peer requests                                 |
| `publish`       |                                | Publish a program (world) on the running `id serve`            |
| `unpublish`     |                                | Remove a dynamic publication from the running serve            |
| `publications`  |                                | List the running serve node's dynamic publications             |
| `repl`          | `shell`                        | Interactive REPL with pipes and subshells                      |
| `put`           | `in`, `add`, `store`, `import` | Store files in blob store                                      |
| `put-hash`      |                                | Store content by hash only (no named tag)                      |
| `send`          |                                | Copy a file from one server to another                         |
| `get`           |                                | Retrieve files by name or hash                                 |
| `get-hash`      |                                | Retrieve file by hash with explicit output path                |
| `cat`           | `output`, `out`                | Output file content to stdout                                  |
| `show`          | `view`                         | Find file by pattern and output content                        |
| `peek`          |                                | Preview with configurable head/tail lines                      |
| `find`          |                                | Find files by query, optionally output content                 |
| `search`        |                                | Search files and list all matches                              |
| `list`          |                                | List all stored files                                          |
| `tag`           | `label`, `link`                | Manage metadata tags on files                                  |
| `migrate-tags`  | `migrate`                      | Add name/file auto-tags to existing files                      |
| `id`            |                                | Print local node public ID                                     |
| `key`           |                                | Export or import a passphrase-wrapped identity key             |
| `keyset`        |                                | Show or change the identity's admin and device keys            |
| `setup`         |                                | Create a native ID: key, recovery codes, genesis               |
| `peers`         |                                | Discover and list known peers                                  |
| `world`         |                                | Mint invites for, and join, multiplayer worlds                 |
| `join`          |                                | Join a world from one `id://ticket` invitation                 |
| `share`         |                                | Mint a signed-release `id://ticket` for a named world          |
| `gallery`       |                                | Administer a program gallery directory                         |
| `registry`      |                                | Browse, search and show worlds in registry lists               |
| `shell-listing` |                                | Publish, inspect and attest signed shell listings              |
| `petname`       |                                | List the petnames one owner gave, read-only                    |
| `login`         |                                | Login bindings, challenge proofs and key unlock                |
| `match-audit`   |                                | Export and verify signed match-audit v0 logs                   |
| `moderation`    |                                | Sign, inspect and resolve moderation labels                    |
| `walk`          |                                | The #9106 walking skeleton, driven by hand                     |
| `host`          |                                | Host mode: run a data root of worlds and operate it            |
| `mcp`           |                                | Serve ID's general MCP gateway over stdio                      |
| `group`         |                                | Groups: create, policy, add, remove, roles, list               |
| `delegate`      |                                | Grant a delegate a scope in a group                            |
| `revoke`        |                                | Revoke a delegation by its grant event ID                      |
| `doc`           |                                | Publish documents; list events/frontier/history                |
| `claim`         |                                | Tag claims on any subject (set, clear, search)                 |
| `compact`       |                                | Reclaim live-class event bytes (one retention pass)            |
| `backup`        |                                | Whole-node streaming `IDBUNDLE/2` backup, verify, sync         |
| `restore`       |                                | Atomically verify and restore an `IDBUNDLE/2` archive          |
| `instance`      |                                | Manage persistent game/utility instances and replays           |
| `graph`         |                                | Evaluate app plans, query and share portable graph collections |
| `nav`           |                                | Navigate the typed object graph (links, threads, paths)        |
| `nav-export`    |                                | Export the note graph as a stamped nav snapshot envelope       |
| `talk`          |                                | Talk pages: post on and list an object's discussion            |
| `hosted`        |                                | Push to and pull from a hosted instance over the bridge        |
| `atlas`         |                                | Search Atlas, the hosted cross-database search surface         |
| `writer-sets`   |                                | Writer sets in the event store (show, expand, discover)        |

### Tag Subcommands

| Subcommand | Aliases                                  | Description                                               |
| ---------- | ---------------------------------------- | --------------------------------------------------------- |
| `set`      | `add`                                    | Set a tag on a file                                       |
| `del`      | `rm`, `remove`, `rem`, `delete`, `unset` | Delete a tag from a file                                  |
| `list`     | `ls`                                     | List tags (supports `--hex`, `--binary`, `--no-truncate`) |
| `search`   | `find`                                   | Search tags with structured query syntax                  |

#### Search Syntax

Search uses structured query terms (space-separated, ANDed together):

| Syntax      | Meaning                                   | Example       |
| ----------- | ----------------------------------------- | ------------- |
| `key:`      | Filter by key name                        | `author:`     |
| `:value`    | Filter by value                           | `:Jane`       |
| `key:value` | Filter by exact key-value pair            | `author:Jane` |
| `"literal"` | Search all fields for literal text        | `"key:value"` |
| `bare`      | Case-insensitive search across all fields | `readme`      |

Quoted strings work in key:value position: `"key:":":value"` matches key `key:` with value `:value`.

### Discover a room and its services

Build the `id-discover` binary from `id-cli`. For a direct, local example,
start a directory in one terminal and copy its printed endpoint ID.

```sh
id-discover announce --listen 127.0.0.1:48701 --service room:arcade \
  --service presence:arcade --service board:arcade
```

In another terminal, replace `ENDPOINT` with that ID.

```sh
id-discover seek --service room:arcade --peer ENDPOINT \
  --addr 127.0.0.1:48701 --room-services --watch
```

The direct form performs no public lookup. To explicitly discover public rooms
instead, build with the `dht` feature and replace `--peer ENDPOINT --addr
127.0.0.1:48701` with `--dht`. Only the room selector goes to Mainline.

Each JSON snapshot includes the room's endpoint, service and expiry. With
`--room-services`, each room also has a `services` array. The client checks
`presence:arcade`, `board:arcade` and `replay:arcade` on that same authenticated
Iroh connection. This example returns presence and board hints. Missing or
timed-out replies leave the room visible. Discard each entry at its own
`expires_at` (Unix seconds) and discard all its services when the room expires.
A hint means the operator advertised a selector. It provides no player count,
verification of scores or guarantee that the advertised application is reachable.

## REPL

The interactive REPL supports shell-like features:

```bash
id repl

> put myfile.txt                  # Store a file
> list                            # List files
> tag set myfile.txt key value    # Set metadata
> tags myfile.txt                 # List tags (also: labels, links)
> label set myfile.txt key value  # Same as tag set
> link set myfile.txt key value   # Same as tag set
> tag search author:Jane          # Structured search syntax
> tag find readme                 # find = search alias
> migrate-tags                    # Add name/file tags to all files
> !head -5 myfile.txt             # Shell escape: run any shell command
> printf 'bread\n' |> put - bakery.txt  # Pipe shell output into a stored file
> $(id id)                        # Subshell expansion
> help                            # Show all commands
```

## Build Variants

| Variant | Command          | Description              | Requires  |
| ------- | ---------------- | ------------------------ | --------- |
| `lib`   | `just build-lib` | Rust CLI only            | Rust      |
| `web`   | `just build`     | CLI with embedded web UI | Rust, Bun |

## Development

### Prerequisites

Enter the Nix dev shell for all required tools:

```bash
nix develop
```

This provides: Rust 1.99.1, clippy, rustfmt, cargo-llvm-cov, cargo-audit, cargo-machete, just, Bun, TypeScript, chromium, firefox.

### Testing

```bash
just test              # All fast tests (Rust + TypeScript unit + typecheck)
just test-rust         # Rust tests only (unit + integration)
just test-unit         # Unit tests only (fast)
just test-integration  # Integration tests only
just test-web-unit     # TypeScript unit tests
just test-e2e          # Playwright E2E (chromium + firefox)
just test-nix          # nix flake check (all checks — runs everything)
just ci                # Full CI check suite
just check             # Fix + CI (run before committing)
```

Test totals are not stated here: a count is a measurement of one run on one
date, and the book's building chapter records counts that way or not at all.

See [`doc/testing-architecture`](../../doc/2026-03-29T00-00-00Z_reference_testing_architecture/2026-03-29T00-00-00Z_reference_testing_architecture.md) for the complete testing reference: 6 test layers, browser coverage matrix, environment comparison, and when to add tests where.

### Nix

```bash
just build-nix                  # Build web variant (nix build)
just build-nix-lib              # Build lib variant (nix build .#id-lib)
just test-nix                   # All CI checks in sandbox (nix flake check)
just test-nixos-playwright-e2e  # Full Playwright in 4 NixOS VMs
```

## Project Structure

See [ARCHITECTURE.md](ARCHITECTURE.md) for detailed system architecture.

```
src/                     # The `id` facade crate: entry point and node bootstrap,
                         # plus the surfaces that compose the crates below
                         # (file ops, currency gateway, hosted binding/export/ingest,
                         # serve proxy, boards, grants)
├── main.rs              # Entry point
└── lib.rs               # Library exports, node bootstrap

crates/                       # Workspace crates in pkgs/id/Cargo.toml
├── id-cli/                   # Clap argument definitions, command implementations,
│                             # REPL, server config
├── id-core/                  # Core types and abuse/budget policy
├── id-store/                 # Blob/content store, metadata tags (alpha/omega dual-index)
├── id-events/                # Signed event store: ingest, chains, forks, range sync
├── id-sync/                  # Peer sync
├── id-web/                   # Web UI server (routes, collab, tags WS, world bridge,
│                             # security layer)
├── id-worlds/                # Worlds: sessions, journal, runtime
├── id-caps/                  # Capability surface and the MCP bridge
├── id-grants/                # Selective-sharing grants model
├── id-groups/                # Groups
├── id-directory/             # Directory
├── id-config/                # Configuration
├── id-currency-registry/     # Currency registry
├── id-transport-nats/        # NATS JetStream-shaped message-stream adapter
├── id-render/                # Rendering-pipeline compiler core
├── id-platform-html/         # Standalone HTML5 + WASM platform for pure Roc apps
├── id-platform-gopher/       # Standalone RFC 1436 Gopher platform server
├── id-platform-gemini/       # Standalone TLS Gemini (gemini://) platform server
├── id-client/                # Client-only Rust facade for native Android client
├── id-pg/                    # Postgres-over-HTTP (PostgREST) foreign-store adapter
├── id-bridge-irc/            # IRC reference bridge core
├── id-import-notion/         # Notion importer
├── id-import-local/          # Local text companion intake manifest importer
├── id-import-atproto/        # Read-only AT Protocol importer
├── id-native-shell/          # Native shell (non-default member)
├── id-hw-shell/              # Hardware shell (non-default member)
├── id-tui-shell/             # Terminal (TUI) shell (non-default member)
├── id-pcap/                  # ID-PCAP-v1 phase capture writer/reader (non-default)
├── id-android-remote/        # Android Iroh remote-drive bridge (non-default)
├── id-bevy-bridge/           # Bevy world projection bridge (non-default)
├── id-wire/                  # Zero-dependency no_std + alloc WireProfile::Thin postcard-v1 codec (non-default)
├── id-store-postgres/        # Opt-in V4 Postgres record-store capability profile (non-default)
└── id-bevy-presenter/        # Bevy 2D presenter-client reference app (non-default)

firmware/                     # ESP32 firmware skeleton (non-default member)

examples/                     # Non-default physics/flock workspace members in pkgs/id/Cargo.toml
├── flock-rapier-replay/      # Same-build Rapier contact replay slice for the ID flock lab (non-default)
├── flock-avian/              # Headless Avian contact replay from a bounded Roc policy trace (non-default)
├── flock-comparison/         # Headless normalized Rapier/Avian measurements over FLOCK1 trace (non-default)
└── flock-component/          # `flock-component-contract` Wasmtime component-model replay crate (non-default)

web/                     # TypeScript frontend
├── src/                 # ProseMirror editor, collab, themes, editor features,
│                        # world surface
└── dist/                # Built assets (embedded in binary)

e2e/                     # Playwright E2E tests
├── tests/autosave.spec.ts                # autosave
├── tests/basic.spec.ts                   # UI fundamentals
├── tests/editor-features.spec.ts         # editor features
├── tests/explorer-small-screen.spec.ts   # small-screen file explorer
├── tests/file-batch.spec.ts              # batch file operations
├── tests/file-create-ready.spec.ts       # file creation readiness
├── tests/file-operations.spec.ts         # file/tag operations
├── tests/hosting-persistence.spec.ts     # hosting persistence
├── tests/navigation.spec.ts              # navigation + SPA
├── tests/offline-drafts.spec.ts          # offline drafts
├── tests/offline-service-worker.spec.ts  # offline service worker
├── tests/websocket.spec.ts               # WebSocket + collaboration
├── tests/route-helpers.ts                # shared test route helpers
└── playwright.config.ts                  # 3-mode config: local / nix sandbox / VM test

nix/tests/                               # NixOS VM integration tests
├── serve-test.nix                       # HTTP API test (curl)
├── e2e-test.nix                         # Chromium --dump-dom DOM test
├── integration-test.nix                 # Full cli_integration suite including serve_tests
├── playwright-e2e-test.nix              # 4-VM full Playwright
├── signed-world-services-contract.nix   # Signed world services contract test
└── world-host-test.nix                  # World host VM test

tests/                        # Integration, e2e, and contract test suite (see tests/README.md)
├── README.md                 # Test suite layout, fixtures, and execution notes
└── cli_integration.rs        # CLI integration tests (alongside e2e, MCP, world, and protocol suites)
```

## Documentation

- [ARCHITECTURE.md](ARCHITECTURE.md) — System architecture and design decisions
- [WEB.md](WEB.md) — Web interface documentation
- [web/README.md](web/README.md) — Wire protocol and frontend details
- [docs/](docs/) — Design-record archive (symlink to the repo-root `doc/` archive)
- [AGENTS.md](AGENTS.md) — AI agent development guidelines

### ID program

A full investigation, design-completion and build-out program for the ID platform is tracked in [#13240](https://github.com/developing-today/code/issues/13240). Its charter is the [program prompt](../../doc/2026-11-23T12-06-42Z_design_id_program_investigation_prompt/2026-11-23T12-06-42Z_design_id_program_investigation_prompt.md); the program epics are [#2056](https://github.com/developing-today/code/issues/2056) and [#9106](https://github.com/developing-today/code/issues/9106). Deliverables include an ID book published under `/code/id/` and a prioritized map of all ID issues with blockers marked.

## Operator and contributor contract (DOC-01)

The contract with the humans and agents who operate and change
ID, in the shape of the fleet package's DOC-01 (#10728):

- **The surface is the code.** The CLI's parsers, the web router,
  the MCP bridge's tool table, the shell contract
  (`contract/shell-contract.v1.json`) and the versioned schemas
  are the authority on what ID can do. Documentation — this
  README, `ARCHITECTURE.md`, `WEB.md`, and the book — must not
  present a designed spelling as shipped. Where a doc and the
  code disagree, the code wins and the disagreement is filed as
  an issue in the same pass it is found.
- **The book is part of the same change.** Any change to a
  command, a flag, a default, a config key, an MCP tool, a web
  route, a schema, a wire format, or an operational procedure
  updates the matching chapter of [`book/`](book/) in the same
  change. The rule is stated for readers in the book's own
  "Keeping this book current" chapter. `create-missing = false`
  in `book.toml` makes a missing chapter a build failure, never
  a stub, and the `id-docs.yml` workflow builds `.#id-docs` on
  `main` so a broken chapter fails by name.
- **Capabilities are a boundary, not a convention.** Capability
  ceilings and quotas are enforced in the host policy point and
  the serving node, never in client goodwill. No change may move
  enforcement into a guest, a client, or a doc.
- **Wire formats are versioned, never edited in place.** A new
  event, frame or schema version is a new `vN` artifact beside
  the old one; the book's schema chapter follows the same rule
  and describes the new version beside the old.

## License

MIT OR Apache-2.0

## Scheduled CI Verification

Recurring CI checks for `pkgs/id` run on UTC cron schedules (plus
`workflow_dispatch`) and are catalogued in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-check.yml`](../../.github/workflows/id-check.yml) (`id`): daily `41 8 * * *` (08:41 UTC).
- [`.github/workflows/id-install-oracle.yml`](../../.github/workflows/id-install-oracle.yml) (`id install oracle`): daily `41 8 * * *` (08:41 UTC).
- [`.github/workflows/id-launchpad-android-tests.yml`](../../.github/workflows/id-launchpad-android-tests.yml) (`id launchpad android tests`): daily `29 7 * * *` (07:29 UTC).
- [`.github/workflows/id-browser-tests.yml`](../../.github/workflows/id-browser-tests.yml) and [`.github/workflows/id-e2e-nightly.yml`](../../.github/workflows/id-e2e-nightly.yml) (`id e2e nightly`): daily `23 7 * * *` (07:23 UTC).
- [`.github/workflows/id-bench.yml`](../../.github/workflows/id-bench.yml) (`id bench`), [`.github/workflows/id-docs.yml`](../../.github/workflows/id-docs.yml) (`id docs`, also on path-filtered `pull_request` and `push` to `main`), [`.github/workflows/id-hosted-worker-tests.yml`](../../.github/workflows/id-hosted-worker-tests.yml) (`id hosted-worker tests`), [`.github/workflows/id-mail-worker-tests.yml`](../../.github/workflows/id-mail-worker-tests.yml) (`id-mail worker tests`), [`.github/workflows/id-mark-assets.yml`](../../.github/workflows/id-mark-assets.yml) (`id mark assets`, also on `push` to `main` touching mark assets), and [`.github/workflows/id-roc-game.yml`](../../.github/workflows/id-roc-game.yml) (`id roc game`): daily `17 7 * * *` (07:17 UTC).
- [`.github/workflows/id-pg-postgrest-contract.yml`](../../.github/workflows/id-pg-postgrest-contract.yml) (`id-pg PostgREST contract`): daily `19 6 * * *` (06:19 UTC).

## Host ABI & Platform Contract

Roc guest worlds, browser apps, and native CLI hosts under `pkgs/id` execute against three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](examples/roc-world/ABI.md), [`host.zig`](examples/roc-world/host/src/host.zig), and [`sandbox.rs`](crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](examples/roc-web-wasm/ABI.md) and [`host.zig`](examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](examples/roc-world/ABI.md#capability-protocol).
