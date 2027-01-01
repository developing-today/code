# id

ID is the user's identity and graph platform. It started as a peer-to-peer file
sharing tool and is now a local-first, federated, capability-based
application platform built on the Iroh networking stack.

## Try ID

- **Web:** [Open Launchpad](https://id-launchpad.developing-today.workers.dev/try/store/)
  to browse apps and read public Chat and Forums without an account.
  Sign in to publish or post. The public catalog is separate from the
  Access-protected Explorer workspace and from the hosted Worker scaffold.
- **Android:** [Install the signed ID Launchpad APK](https://github.com/developing-today/code/releases/tag/id-launchpad-android)
  to browse the same public catalog and play bundled apps offline.
  See the [Android build and install guide](https://github.com/developing-today/code/blob/main/pkgs/id/android/README.md)
  for build instructions and details on which features need a connection.
- **Your own node:** Follow the [quickstart](getting-started/quickstart.md)
  for the CLI, or [run the web UI](reference/web-ui.md) against your own data.

## Platform components

- **Content-addressed objects.** A file is stored under the hash of its
  bytes in an Iroh blob store. A human-readable name points at the hash, so
  the same content is the same object on every node that holds it.
- **P2P file sharing over Iroh.** Nodes store, retrieve, and send files by
  name or by hash, locally or against a remote node named by its 64-hex
  node ID. Peer discovery runs over gossip, mDNS, and an optional DHT
  lookup.
- **Worlds with Roc guests.** A world is a multiplayer program written in
  Roc, compiled to an import-free Wasm module, and run by a host under the
  [Plaza ABI v1](../examples/roc-world/ABI.md). Guests have no direct access to the filesystem, the
  network, the clock, or randomness; every effect goes through the
  [capability protocol](../crates/id-caps/WANTS_PROTOCOL.md).
- **Capabilities.** World access is granted as capabilities: an invite
  minted by a host's admin, a per-world ceiling that bounds what any
  program in the world may request, and provider grants enforced on the
  host side. Reaching a node grants no authority on that node.
- **The directory.** A home-server directory holds accounts, groups,
  invites, and keysets, recorded in an append-only journal and replayed
  through the same code path as live changes.
- **The hosted edition.** A per-user edition of the same system runs as a
  Cloudflare Worker (`pkgs/id/hosted-worker`) with one `UserDO` Durable
  Object per bound user (plus `TenantOpsDO`, `PublicPlaneDO`, and `BlobHolderDO`), backed
  by D1 (`TENANCY_DB`) and US/EU R2 buckets under jurisdiction rules. It
  deploys declaratively via [`wrangler.deploy.toml`](../hosted-worker/wrangler.deploy.toml) and
  [`.github/workflows/id-hosted-worker-deploy.yml`](../../../.github/workflows/id-hosted-worker-deploy.yml) (#27686); local
  `wrangler.toml` dev runs still fail closed on jurisdiction.

The code lives in the Cargo workspace at `pkgs/id/` in `developing-today/code`.
It includes the root `id` facade, crates under `pkgs/id/crates/`, firmware,
and workspace example packages such as `id-flock-rapier-replay`. See
[The crates](library/crates.md) for the inventory, or use
`cargo metadata --no-deps --format-version 1` from `pkgs/id/` for the
workspace membership of your checkout.

## Why ID exists

Before ID, each of the user's tools kept its own store in its own shape, and
each program that needed identity, files, or shared state built its own
version of them. ID replaces those separate stores with one platform:

- **One object store for files and records.** Files, documents, signed
  events, and world state all live in content-addressed or signed,
  journalled stores with one set of rules for naming, tagging, and sync,
  instead of one ad-hoc store per application.
- **Identity and authority in one place.** Accounts, groups, delegation,
  key custody, and recovery are directory functions. World access is a
  capability issued against that identity, not a password per program.
- **Local-first, hostable by anyone.** A node runs entirely on one
  machine from a data directory. Hosting is an explicit act — `id serve`
  — and remote commands are clients only: they connect out to a host and
  never host a world themselves. The hosted edition is a per-user
  backstop built from the same stores, not a requirement.
- **Programs that cannot exceed their grant.** A Roc guest is a pure
  function over its model plus a list of capability requests. The host
  answers each request only if the world's ceiling and the participant's
  grant allow it; a known but ungranted request returns a refusal, never
  silent execution.

## Who it serves

- **The user, at the command line.** The `id` binary is the owner's tool:
  file commands (`put`, `get`, `find`, `list`, `cat`, `show`, `peek`),
  the `tag` family, `serve`, the `world` client commands, `group`,
  `doc`, `claim`, `key`, and `keyset`. Running `id` with no subcommand
  starts the interactive REPL. Non-default shell workspace binaries
  include `id-native-shell` (the Bevy desktop shell) and `id-tui-shell`
  (the ratatui terminal shell).
- **Agents in worlds.** An agent joins a world with a capability and acts
  through the world session protocol. The MCP bridge in the `id-caps`
  crate translates MCP tool calls into world session frames under a
  policy point that checks a capability ceiling, charges quota before
  execution, and writes one signed audit event per action. The bridge is
  a library translator for agents in worlds; the general MCP gateway has a stdio host, with graph resolution and endpoint forwarding still pending in
  `pkgs/id`. See [Agents in worlds: the MCP bridge and policy](concepts/mcp-and-agents.md)
  and [The MCP bridge](reference/mcp.md).
- **Hosted per-user edition users.** A bound hosted user gets one Durable
  Object holding that user's key-value data, blob references, and a
  signed-object bridge store that acts as a sync peer. The binding
  ceremony is native code (`pkgs/id/src/hosted_binding.rs`); the Worker
  side (`pkgs/id/hosted-worker`) implements the HTTP API, Durable Object
  classes, and declarative production deployment (`wrangler.deploy.toml`
  and `.github/workflows/id-hosted-worker-deploy.yml`, #27686), while
  local `wrangler.toml` keeps the local dev/test contract. See
  [The hosted edition](concepts/hosted.md) and
  [The hosted Worker API](reference/hosted-worker.md).

## The surface map

ID is one platform with several surfaces. The map below is the whole
system on one page; [The shape of the system](getting-started/shape.md)
explains how the pieces fit together.

| Surface                      | What it is                                                                                                                                                                                                                                                                                                                                                                                                                                                | Where it is covered                                                                                   |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| The crates                   | The `id` facade, split workspace crates, firmware, and example members.                                                                                                                                                                                                                                                                                                                                                                                   | [The crates](library/crates.md), [The id facade crate](library/facade.md)                             |
| The `id` binary              | The CLI: 52 top-level commands and 270 leaf commands in the non-web profile, plus `login serve` with web support (per the live Clap recount in [The id command line](reference/cli.md), recounted 2026-12-24), including `serve`, the only command that hosts files, a world, or the web UI                                                                                                                                                               | [The id command line](reference/cli.md)                                                               |
| The `id-native-shell` binary | A Bevy desktop client for the world shell contract; a workspace member but not a default member, so a normal `id` build never builds it                                                                                                                                                                                                                                                                                                                   | [id-native-shell](reference/native-shell.md)                                                          |
| The REPL                     | The interactive shell started by `id repl` or by bare `id`, with its own parser, its own command set, and shell features (command substitution, the `\|>` pipe-in operator, here-strings, and heredocs)                                                                                                                                                                                                                                                   | [The interactive REPL](reference/repl.md)                                                             |
| The web UI                   | The `id-web` crate served by `id serve --web` (bind default `127.0.0.1`, port default `3000`): file browser, collaborative editor, world pages, program gallery, and the HTTP and WebSocket APIs — 85 distinct main-router paths (95 method bindings) across the core Explorer, world bridge, gallery, registry, and runs surfaces (76 paths / 86 bindings without the runs surface), plus the merged `default_home` (206 route registrations) sub-router | [The web UI: pages and HTTP API](reference/web-ui.md), [WebSocket protocols](reference/websockets.md) |
| The hosted Worker            | `pkgs/id/hosted-worker`: a Cloudflare Worker front door forwarding to one `UserDO` Durable Object per bound user (plus `TenantOpsDO`, `PublicPlaneDO`, and `BlobHolderDO`), with 41 `UserDO` method routes across 37 paths (27 caller data-plane, 3 Worker-internal, and 11 migration-control); deployed declaratively via `wrangler.deploy.toml` (#27686)                                                                                                | [The hosted Worker API](reference/hosted-worker.md)                                                   |
| The MCP bridge               | `id_caps::mcp_bridge` and `id_caps::mcp_policy`: a library-level translator from 7 pinned MCP v1 tools to world session frames, plus the host-side policy point; distinct from the general gateway's stdio host                                                                                                                                                                                                                                           | [The MCP bridge](reference/mcp.md)                                                                    |

## How to read this book

- **First run:** [Installation and provisioning](getting-started/installation.md),
  then [Quickstart](getting-started/quickstart.md). You will have a built
  `id` binary, a verified version string, and one complete store, fetch,
  tag, and find run.
- **Understanding the system:** [The shape of the system](getting-started/shape.md),
  then [Architecture](concepts/architecture.md), then the concept chapter
  for the part you are working in — the file core, worlds, capabilities,
  identity and the directory, sync, events, residency, the hosted
  edition, shells, agents, and currency.
- **Looking up an exact surface:** the reference part gives, for every
  command, page, endpoint, and protocol, its invocation shape, its flags
  with their literal defaults, its behaviour, and its failure shapes.
- **Building on the library:** the library part covers the crates as a
  Rust API, starting from the facade; the tutorials walk through complete
  tasks end to end.
- **Design work:** the design part is explicitly design. Those chapters
  describe the recorded design programme — 408 ID design records in the
  repository's `doc/` archive (counted 2026-11-23) — and each one states
  what exists today before it describes what is designed.

## Conventions used in this book

- **Defaults are stated literally.** When a flag, parameter, or setting
  has a default, the default is given as the value itself — for example
  "web port (default `3000`)", "world name (default `lobby`)",
  "checkpoint interval (default `1000`)".
- **Source wins over help.** Where a binary's help text, a README, or a
  package document disagrees with the source, this book states the source
  behaviour and names the disagreement. The surveys behind this book
  recorded 56 numbered disagreements across the CLI, library, web and
  configuration, and design-record surfaces (surveyed 2026-11-23); the
  chapters note the ones that affect their surface instead of silently
  picking a side.
- **Secrets are named, never valued.** This book gives secret names,
  token file paths, flag names such as `--web-token` and
  `--world-admin-token`, and environment variable names such as
  `ID_WEB_TOKEN` and `ID_WORLD_ADMIN_TOKEN`. It never prints a secret
  value. Passphrases for `id key` and `id keyset` are hidden prompts in
  the tools themselves, never flags.
- **Design is marked as design.** A chapter in the design part, and any
  designed-but-unshipped behaviour mentioned elsewhere, is labelled as a
  design with its tracking issues named. Designed behaviour is never
  written as if it works today.
- **Numbers are dated.** Command, flag, route, crate, and record counts
  carry their survey date (2026-11-23, at commit `1ccb4a19457`). A number
  without a date in this book is a constant of the code — a default, a
  limit, a version — not a measurement.
- **Chapters are self-contained.** Each chapter defines its terms where
  it first uses them and cross-links instead of assuming you have read
  the chapters before it.

## Canonical living specifications and CI

- Capability negotiation and wants protocol: [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md)
- Roc world host/guest ABI contract: [`pkgs/id/examples/roc-world/ABI.md`](../examples/roc-world/ABI.md)
- Scheduled workflow registry: [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md)
- ID CI gate (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts): [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml)
- Roc game CI gate (`17 7 * * *` UTC daily + `workflow_dispatch`): [`.github/workflows/id-roc-game.yml`](../../../.github/workflows/id-roc-game.yml)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md)

## Host ABI & Platform Contract

Across the chapters in this book, Roc guest worlds, browser apps, and native CLI tools execute against three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../examples/roc-world/ABI.md), [`host.zig`](../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../examples/roc-web-wasm/ABI.md) and [`host.zig`](../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
