# FAQ

Answers here state only what the rest of this book establishes, and each answer names the chapter that carries the full treatment. Where the honest answer is "not yet" or "there is no such verb", the answer says that.

## What is a world?

A world is a hosted, multiplayer program space: a guest program (normally a Roc module compiled to Wasm) whose state is a fold over a signed, ordered journal of inputs, with participants joining under capabilities that say what each of them may do. One node hosts a world with `id serve --world`; everyone else's world commands are clients of that host. The concepts are in [Worlds and the Roc guest runtime](../concepts/worlds.md); joining one is [Tutorial: join a world and run a guest app](../tutorials/join-a-world.md).

## Where does my data live?

In the node's data directory: the current directory by default, the `--data-dir <DIR>` directory when that global flag is given, or `.iroh/<NAME>/` for a node created with `--new [<NAME>]`. Inside it, files live in `.iroh-store/`, the group log in `groups.jsonl`, documents and claims in `events/`, tags' registry in `.iroh-meta/registry.json`, and each hosted world's journal in `.id-worlds/<NAME>/`. The item-by-item table is in [Backup, restore and data directories](backup-and-restore.md).

## What is the difference between a tag and a claim?

A tag is file metadata: a key and an optional value attached to a stored file, held in the tag store, set with `id tag set <FILE> <KEY> [VALUE]`. A claim is a named statement about a subject, held in the event store, set with `id claim set <SUBJECT> <NAME> [VALUE]`, and it carries a scope — `shared` or `local` — that a tag does not have. They are different stores, different commands and different subjects: tags describe files; claims make scoped statements about subjects. See [The tag family](../reference/cli-tags.md), [Groups, documents, claims and keys](../reference/cli-groups-identity.md), and the worked example in [Tutorial: organise a library with tags and claims](../tutorials/organise-with-tags.md).

## Can I delete a file?

Yes — but not from the top-level command line. The clap CLI has no delete, rename or copy command at all. Those operations exist in the interactive REPL (`delete <NAME>` / `rm <NAME>`, `rename <FROM> <TO>`, `copy <FROM> <TO>`), in the web UI, and in the shared FileOps layer underneath both. Underneath, `FileOps::delete` is a hard delete of the name, its metadata and its archives; the blob bytes themselves survive until garbage collection, and the web layer builds a separate soft-delete and restore pair on top. See [The interactive REPL](../reference/repl.md) and [Sync, replication and FileOps](../concepts/sync.md).

## Why is there no MCP server yet?

The agents-in-worlds code contains a translator and policy point: `mcp_bridge` maps a tool call to a world-session frame (or local answer or session close), and `mcp_policy` checks the capability ceiling, charges quota before execution and writes a signed audit event. Separately, `id mcp serve` hosts the general gateway over stdio and lists its built-in management tools. It forwards to local MCP servers named with `--stdio NAME=COMMAND`, and with `--nav` also serves the read-only `id_nav` tool over `--event-store` (optionally joined with a board view via `--board-store` and `--board`, plus `--hide` and `--mute`). Graph publication resolution is not wired yet, and the agents-in-worlds bridge is not connected to this server. There is no HTTP transport or ID entry in the mcpx configuration. The full account is in [The MCP bridge](../reference/mcp.md) and [Agents in worlds: the MCP bridge and policy](../concepts/mcp-and-agents.md).

## What does the hosted edition run today?

`pkgs/id/hosted-worker` ships three Wrangler configs: `wrangler.deploy.toml` for declarative production deployment via `.github/workflows/id-hosted-worker-deploy.yml` (#27686) — binding `UserDO`, `TenantOpsDO`, `PublicPlaneDO`, and `BlobHolderDO` (`BLOB_HOLDERS`, migration `v4`, #29536, #29557) Durable Objects, the provisioned `TENANCY_DB` D1 database, US and EU R2 buckets (`BLOBS_US`, `WORLD_BLOBS_US`, `BLOBS_EU`, `WORLD_BLOBS_EU`), `[vars]` `REGISTRY_CACHE_TTL_MS = "30000"` (#29625), and both cron triggers `23 */6 * * *` and `41 * * * *` (#29651; tracked under Surface 7 `id-hosted-worker GC sweep` in `doc/fleet-schedule-registry.md`), while `TENANT_WORKERS`, `BLOBS_FEDRAMP`, and `WORLD_BLOBS_FEDRAMP` remain omitted due to Cloudflare account entitlements and fail closed when absent — `wrangler.toml` for local development under `wrangler dev` (where valid requests still fail closed with 503 `jurisdiction_unavailable` by design because local workerd does not enforce jurisdiction restrictions), and `wrangler.test.toml` for the Vitest/Miniflare test suite. See [Running a node: serve, worlds and the hosted edition](services.md) and [The hosted edition](../concepts/hosted.md).

## How do two nodes find each other?

Through the discovery layers serve runs by default: gossip on the topic from `defaults.json` (fallback constants `id-peer-discovery-v1` and `id-public-discovery-v1`), mDNS on the local network, bootstrap node IDs, and relay-assisted connection. Each layer has an off switch — `--no-gossip`, `--no-mdns`, `--no-default-bootstrap`, `--no-relay` — and the mainline DHT is opt-in with `--dht`. The operational table is in [Running a node: serve, worlds and the hosted edition](services.md). Precedence note (disagreement CLI-6, now resolved in `crates/id-cli/src/cli/mod.rs`): current `--help` states directly that `defaults.json` comes first and the hardcoded constants are fallbacks used only when the file supplies no value or `--no-default-topic` is passed. See [Troubleshooting](troubleshooting.md).

## I ran `id` and got user and group IDs, not a prompt. What happened?

That binary is GNU coreutils `id`, a different program that happens to share the name; on the surveyed machine it sits at `/etc/profiles/per-user/user/bin/id`. This book's `id`, run with no subcommand, starts the interactive REPL. Check which binary the path resolves, and check `id --version`: this book's binary prints a two-line long version whose second line reports the embedded defaults provenance. Old builds of this book's own binary are a second version of the same trap; see [Troubleshooting](troubleshooting.md).

## Is there a backup command?

Yes. Whole-node `IDBUNDLE/2` backup and restore are shipped under `id backup` (`create`, `verify`, `restore`, `push`, `pull`) and `id restore` (`crates/id-cli/src/cli/backup.rs`, #22035), supporting consistent online archiving and optional `BagIt` v1.0 companions. Narrower verbs also exist: `id world journal backup <DIR> <OUT>` for one world's journal (the output path must not already exist, and the journal must pass `journal check` first), `id host export` / `id host import` for a hosted world, and the `id key export` family for keys. The full command surface and underlying data-directory layout are in [Backup, restore and data directories](backup-and-restore.md).

## Can anyone write to my node?

Only writers the node admits: this machine's own keys, node IDs passed with `--allow-node <IDS>`, and node IDs listed one per line in the `.iroh-allowed` file in the data directory. The exception is `--open-writes`, which lets any peer write and is documented in its own help text as insecure. See [Running a node: serve, worlds and the hosted edition](services.md).

## Why does `id world --help` work on a build where world commands fail?

The world command tree stays visible in every build. Dispatch requires `world-state`, which owns journal, replay/rendering and receipt surfaces; without it, commands report `this build has no world-state support`. A state-only build can enable `world-state` without `sandbox-exec`: state commands continue to work, while program compilation/execution commands and `match-audit` remain visible and report the missing execution capability. `world` and `sandbox` are compatibility aliases for the new feature names. See [Troubleshooting](troubleshooting.md).

## What is a guest?

The program that runs inside a world: a Roc, Rust SDK, or Zig module compiled to Wasm (for example via [`platform.roc`](../../examples/roc-world/platform.roc), capability-free [`platform-pure.roc`](../../examples/roc-world/platform-pure.roc), or [`rust-world`](../../examples/rust-world/src/lib.rs)), exporting [Plaza ABI v1](../../examples/roc-world/ABI.md), which receives inputs through the host, asks for effects through capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), and returns views. The host owns the journal, the capabilities and the limits; the guest owns the world's logic and its folded state. See [Worlds and the Roc guest runtime](../concepts/worlds.md) and [Glossary](glossary.md).
