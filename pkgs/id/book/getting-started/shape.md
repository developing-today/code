# The shape of the system

This chapter is the whole system on one page: the crates, the surfaces,
how a file moves, how a world runs, and where data lives. Every other
part of this book expands one section of this page.

## The workspace: a facade plus 38 workspace members

`pkgs/id/` is a Rust workspace of 39 packages: the root package `id`
version `0.1.0` (the facade) and 38 `workspace.members` (33 crates under
`pkgs/id/crates/`, `firmware`, and four `examples/flock-*` crates).
Default members are 25 packages: the root plus 24 crates. Fourteen workspace
members — `id-wire`, `id-pcap`, `id-store-postgres`, the three shell crates (`id-native-shell`,
`id-hw-shell`, `id-tui-shell`), `id-android-remote`, `id-bevy-bridge`,
`id-bevy-presenter`, `firmware`, and the four `examples/flock-*` crates —
are not default members, so a plain `cargo build` in
`pkgs/id/` never acquires the Postgres, Bevy desktop, hardware, or flock dependencies. Three vendored
crates — `vendor/p2panda-sync`, `vendor/p2panda-encryption`, and the
`vendor/kdl` fork — are excluded from the workspace.

The facade is not a re-export shim. [The facade crate root](../../src/lib.rs) declares
first-party modules (among them `backup`, `currency`, `fileops`,
`grant_service`, `hosted_binding`, `hosted_export`, `hosted_ingest`, and
`structured_logging`) alongside the re-exports that make the split
crates reachable as `id::<name>`. The shipped `id` binary is itself an
embedding consumer of that surface: `pkgs/id/src/main.rs` imports the
CLI types and command functions through `id::…`.

Dependency direction runs one way, from leaves to surfaces:

| Layer             | Crates                                                               | What each owns                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ----------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Foundation        | `id-core`                                                            | The leaf modules everything depends on (20 workspace production dependents): content IDs, the graph record model, signed envelopes, discovery, the port contract vocabulary, and the constants `KEY_FILE = ".iroh-key"`, `CLIENT_KEY_FILE = ".iroh-key-client"`, `SERVE_LOCK = ".iroh-serve.lock"`                                                                                                                                                     |
| Data              | `id-store`, `id-events`                                              | `id-store`: the blob store, tags, documents, search, and the signed event-header chain. `id-events`: the event store, the group projection, writer sets, and sync gating                                                                                                                                                                                                                                                                               |
| Platform services | `id-caps`, `id-groups`, `id-sync`, `id-directory`                    | `id-caps`: the capability catalog, execution limits, and the world manifest. `id-groups`: group policy and enforcement, the blob gate, group encryption. `id-sync`: log sync, the meta protocol, FileOps, envelopes, and artifacts. `id-directory`: the home-server directory, invites, keysets, recovery, and seitan admission                                                                                                                        |
| Worlds and web    | `id-worlds`, `id-web`                                                | `id-worlds`: the world runtime, sessions, the wasmtime sandbox, and cross-world authority (194 `src/` `.rs` files; `id-core` has 218 `src/` `.rs` files). `id-web`: the HTTP and WebSocket server, routes, templates, and markdown                                                                                                                                                                                                                     |
| Application       | `id-cli`                                                             | Argument parsing, command implementations, the REPL, and the server-config loader                                                                                                                                                                                                                                                                                                                                                                      |
| Standalone        | `id-config`, `id-currency-registry`, `id-render`, `id-import-notion` | `id-config`: the versioned configuration contract (`id-client` production dependent; the facade names it only in dev-dependencies). `id-currency-registry`: the currency control-plane registry (facade only). `id-render`: the rendering pipeline compiler core (4 production dependents: `id-web`, `id-platform-html`, `id-platform-gopher`, and `id-platform-gemini`). `id-import-notion`: the Notion importer inventory primitives (no dependents) |
| Shells            | `id-native-shell`, `id-hw-shell`, `id-tui-shell`                     | The Bevy native reference shell, the ESP32-class hardware shell spike, and the ratatui terminal shell. All three consume the facade with `default-features = false, features = ["world"]` (`id-tui-shell` also pulls optional `id-caps`, `id-core`, and `id-worlds` under default `world-mux`)                                                                                                                                                         |

The split is recorded history, not a plan: the code was one crate and
was divided in numbered steps of umbrella issue #3447 — `id-core` in
Phase 1, then `id-caps`, `id-store`, `id-events`, `id-sync`, `id-groups`,
`id-worlds`, `id-directory`, `id-web`, and `id-cli` in steps 1 to 7b.

## The surfaces

Fourteen binaries exist in the workspace: six by Cargo's implicit
`src/main.rs` rule (`id`, `id-native-shell`, `id-tui-shell`, `id-firmware`
in `firmware/`, `id-flock-avian`, and `id-flock-comparison`), two declared
by explicit `[[bin]]` sections in their `Cargo.toml` (`id-bevy-presenter`,
`id-import-atproto`), and six `src/bin/*.rs` helper binaries (`id-discover`
and `id-replay` in `id-cli`; `id-atlas-notes`, `id-graph-export`, and
`id-graph-sign-names` in `id-core`; and `id-atlas-notes-access` in
`id-directory`).

- **The CLI** (`id`, from the root package). 52 top-level commands and
  270 leaf commands in the non-web profile (plus `login serve` with web
  support; recounted from live Clap 2026-12-24, parser definitions in
  `crates/id-cli/src/cli/`). The 2026-12-03 recount found 230 distinct
  long flags by a balanced scan of every `#[arg(... long ...)]` field
  in `crates/id-cli/src/cli/*.rs`, test modules excluded: an explicit
  `long =` name wins, other fields are kebab-cased; visible aliases
  and clap's automatic `--help` are not counted; that flag count has
  not been re-derived since.
  `id serve` is the only command that hosts: blobs, optionally a world,
  and optionally the web UI. Every other command is a client or a local
  operation. Running `id` with no subcommand starts the REPL.
- **The REPL** (`id repl`, alias `id shell`, or bare `id`). The REPL has
  its own parser — a line is whitespace-split and matched against literal
  patterns — so clap flags and defaults do not exist inside it except
  where a hand parser re-implements them. It adds commands the CLI does
  not have (`delete`, `rename`, `copy`) and lacks the CLI's `serve`,
  `world`, `group`, `doc`, `claim`, `key`, and `keyset` families. Its
  modes are `Local` (direct store), local-serve (operations proxied to a
  running local `serve`, detected by `.iroh-serve.lock`), and
  `RemoteNode` (started as `id repl <NODE>`).
- **The web UI** (`id-web`, behind the root crate's `web` feature).
  Served by `id serve --web` with bind default `127.0.0.1` and port
  default `3000`. The main router holds 85 distinct paths and 95 method
  bindings (or 76 paths and 86 bindings without the runs surface, before merging `default_home_routes()`): file pages, a ProseMirror collaborative
  editor, the world bridge surface, the program gallery, and five
  WebSocket routes (collaborative editing, tag changes, the world
  session bridge, the `/ws/stream` activity stream, and loopback run
  sessions `/v1/sessions/{id}/socket`; see [WebSocket protocols](../reference/websockets.md)). A second, program-only router (`create_program_router`) holds 21 paths (25 method bindings) and is
  what a publication mount serves.
- **The hosted Worker** (`pkgs/id/hosted-worker`). A Cloudflare
  Worker front door forwards already-authenticated requests to one
  `UserDO` Durable Object per bound user; the object exposes 41 method
  routes across 37 paths (23 caller data-plane/bridge/log paths with 27
  method routes over key-value data, blob references, custody, usage and
  metering, export, the storage contract, event-log/consumer-group routes,
  and the signed-object bridge, 3 Worker-internal operational paths, plus
  11 internal `/v1/migration/*` paths with 11 method routes). Its local `wrangler.toml` authorizes no account-level deployment,
  and under local `workerd` it fails closed with 503 `jurisdiction_unavailable`
  for every fully valid request, by design; declarative production deployment
  uses `wrangler.deploy.toml` and `.github/workflows/id-hosted-worker-deploy.yml`
  (#27686) with provisioned `TENANCY_DB` (migrations `0001`–`0005`,
  `schema_version = 5`) and US/EU R2 buckets (`BLOBS_US`, `WORLD_BLOBS_US`,
  `BLOBS_EU`, `WORLD_BLOBS_EU`). A second package, `pkgs/id/worker-poc`, is a
  proof of concept that runs one example world in a Worker isolate; it is not
  a production path.
- **The native shell** (`id-native-shell`, Bevy). A desktop client for
  the F13.1 shell contract in `pkgs/id/contract/shell-contract.v1.json`
  (contract `id-shell`, [current version and revision](../concepts/shells.md)). It connects to a world
  host, renders the host's view frames, and adds no frame kinds. Its
  argument parser is hand-rolled: it has no `--help` or `--version`, and
  an unknown flag is an error with exit code 2.
- **The hardware shell** (`id-hw-shell`). A library crate, not a binary:
  the shell contract reduced to presence, journal-head state, and
  confirm/act form answers, for ESP32-class devices. It is
  transport-free by design and builds exactly two client frame kinds,
  `join` and `form_result`.

Agents reach worlds through one more surface, the MCP bridge: a library
translator in `id-caps` (7 pinned MCP v1 tools) plus its policy point.
The general MCP gateway has a stdio host; graph publication resolution and endpoint forwarding remain pending. See [The MCP bridge](../reference/mcp.md).

## How a file moves

1. **Store.** `id put hello.txt` hands the bytes to FileOps
   (`id-sync`), the single put/rename/copy/delete implementation used by
   the CLI, the REPL, the meta protocol, and the web UI. The bytes land
   in the Iroh blob store as an immutable blob named by its hash. A name
   in the tag store points at the hash, and FileOps stamps the identity
   tag keys `name`, `file`, and `path`, plus the `origin` key at first
   write.
2. **Rename and replace.** Renaming a name does not move bytes; it moves
   the name and archives the displaced name as
   `{name}.archive.{unix-ts}`. That archive name form is a reserved
   namespace: FileOps refuses it as a user file name.
3. **Fetch.** `id get hello.txt` resolves name to hash through the tag
   store and reads the blob. With a 64-hex node ID as the first
   positional argument, the same commands operate on a remote node
   instead: the request travels over the meta protocol (ALPN
   `/iroh-meta/3`) to that node's store.
4. **Serve and sync.** `id serve` holds the store open for peers,
   announces through gossip discovery (topic `id-peer-discovery-v1`),
   mDNS local discovery (on by default), and DHT lookup (off by
   default; `serve --dht` enables it). `id send` copies a file from one
   server to another with no bytes passing through the client. Signed
   events — documents, claims, group operations — move through the
   event store and log sync, not through the blob path.

## How a world runs

1. **Author.** A world program is Roc source against the shared platform
   package in `pkgs/id/examples/roc-world/`. `id world new <DIR>`
   scaffolds `main.roc`, `build.sh`, and `README.md`. The guest provides
   eight functions: `init`, `update`, `view`, `layout`, `records`,
   `wants`, `snapshot`, and `restore`.
2. **Compile.** The program compiles to an import-free Wasm module under
   Plaza ABI v1: the module may export `memory` plus 16 `plaza_*` export names
   and imports nothing — no WASI, no filesystem, no network, no clock,
   no randomness. Alongside the standalone example guests in `pkgs/id/examples/`,
   393 packaged apps ship under `pkgs/id/apps/*/app.toml`, including the
   packaged two-player tic-tac-toe in `pkgs/id/apps/tic-tac-toe/`.
3. **Host.** Only `id serve --world` hosts a world. Hosting requires
   `--world-admin-token`; the world name defaults to `lobby` and its
   files live in `.id-worlds/<NAME>/`. The host runs the guest in the
   `id-worlds` wasmtime sandbox under literal limits: fuel default
   `10000000`, guest memory default `16` MiB, message size default
   `1024` KiB, total world memory default `64` MiB, open worlds default
   `256`, sessions default `1024`, checkpoint interval default `1000`
   events.
4. **Effects by capability.** The guest returns its effect requests from
   `wants` as a JSON document of subscriptions and capability requests
   (`time.now`, `chat.say`, `records.read`, `kv.get`, and the rest of
   the catalog in `id_caps::world_caps`). The host answers each request
   with a participant-0 update event, journalled so replay feeds the
   same events back. Grants and ceilings are enforced on the host: the
   default capability policy is `deny`, and an ungranted request returns
   a refusal event with a stable error code such as `cap_denied`.
5. **Join.** Every `id world …` subcommand is a client. A participant
   joins with a capability from `id world invite`, which requires the
   admin token and a display name; roles run from `spectator` to
   `builder` and `moderator`, invite expiry defaults to 7 days, and the
   maximum expiry is 30 days. Shells — terminal, browser, native,
   hardware, tui, and android — speak the same session protocol to the
   host over Iroh, WebSocket, SSH, or HTTPS/SSE.

## Where data lives

| Data                                                   | Store                                                                                                                                                | Location                                                                                                                                                        |
| ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| File bytes                                             | Iroh blobs `FsStore` (redb plus data files)                                                                                                          | `.iroh-store/` in the data directory; in-memory under `serve --ephemeral`                                                                                       |
| File names and metadata tags                           | Tag store over Iroh docs namespace pairs (global, node-private, custom)                                                                              | Under `.iroh-store/docs/`; namespace registry at `.iroh-meta/registry.json`, registry version 1                                                                 |
| Signed events (documents, claims, groups, writer sets) | Event store, redb file `events.redb`, format marker `id.events.store.v9`                                                                             | The `events/` directory in the data directory (the `--event-store` default)                                                                                     |
| Group log                                              | Append-only JSONL                                                                                                                                    | `groups.jsonl` in the data directory (the `--groups-log` default)                                                                                               |
| Directory accounts, groups, invites                    | Directory journal, one JSON entry per line, 17 entry kinds                                                                                           | `directory.jsonl` beside the server config that provisions it                                                                                                   |
| World state                                            | Per-world journal plus content-addressed Wasm modules                                                                                                | `.id-worlds/<NAME>/` in the data directory                                                                                                                      |
| Node and client keys                                   | Key files                                                                                                                                            | `.iroh-key` and `.iroh-key-client` in the data directory; keysets in `.id-keyset.jsonl` and `.id-keyset-client.jsonl`                                           |
| Hosted user data                                       | One `UserDO` Durable Object per bound user (SQLite schema version 3) plus US/EU R2 buckets for blob bytes and `TENANCY_DB` D1 (`schema_version = 5`) | Deployed via `pkgs/id/hosted-worker/wrangler.deploy.toml` and `.github/workflows/id-hosted-worker-deploy.yml` (#27686); local `wrangler.toml` stays fail-closed |

The full inventory is [Data stores and schemas](../reference/data-stores.md).

## Shipped and design: the discipline of this book

ID has two records, and this book keeps them separate. The shipped
record is the source tree: the surveys behind this book read the parser,
the crates, the routers, and the Worker at commit `1ccb4a19457` on
2026-11-23, and the getting-started, concepts, reference, and library
parts describe only what that tree does. The design record is the
archive: 408 ID design records among the 2,917 paths under the
repository's `doc/` directory (counted 2026-11-23), plus the open issues
they name. The design part of this book describes that record as design.

The two records disagree in named places, and the disagreements are data,
not embarrassments to smooth over. The surveys recorded 56 of them: the
README gives `list` an `ls` alias the parser does not have (CLI-1);
the README's Cargo quick start misdescribed `--no-default-features` (CLI-2, fixed with DES-10);
the hosted Worker README's route list describes a first slice the code
has passed (WEB-9); the MCP v1 tool list once contained `presence.set`, a tool
the bridge refused on every call (WEB-13, resolved by removing it in #22376); `README.original.md` is not an
original README at all but the earliest ID concept sketch, with an access
model the capability system replaced (DES-8; it now carries a status header stating that). Where a chapter meets one,
it states the source behaviour, names the disagreement by its survey
number, and moves on. A claim this book could not pin against the source
is marked unverified in the chapter where it appears; a claim with no
such mark is one the surveys verified.

## Canonical living specifications and CI

- **Plaza Host ABI v1 (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) defines `16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`), and `8` `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), implemented in [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig) and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`) & native stdio (`roc-stdio`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines `14` `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) plus linear `memory`, `web_abi_version() -> 1`, and the same `8` `roc_*` guest callbacks ([`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig)). The native `x64musl` and `arm64musl` stdio platform [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) binds `3` pure callbacks (`roc_init`, `roc_update`, `roc_view`), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) specify guest capability `wants` declarations, ceilings, and provider side-contracts.
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
