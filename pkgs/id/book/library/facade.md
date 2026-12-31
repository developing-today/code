# The id facade crate

Source: primary sources are [pkgs/id/src/lib.rs](https://github.com/developing-today/code/blob/main/pkgs/id/src/lib.rs), [pkgs/id/Cargo.toml](https://github.com/developing-today/code/blob/main/pkgs/id/Cargo.toml), and [pkgs/id/src/main.rs](https://github.com/developing-today/code/blob/main/pkgs/id/src/main.rs). This chapter is complete without following those links; they record provenance only.

The root package `id` (version 0.1.0, edition 2024, rust-version 1.96) is the facade for the workspace described in [The crates](crates.md). It is not a thin re-export shim. `pkgs/id/src/` owns 42 modules of first-party code, and `src/lib.rs` re-exports 94 modules from nine sub-crates at `id::` paths (plus `id-groups` via `src/groups/mod.rs`, ten sub-crates in total), plus a curated set of individual types, functions, and constants. A Rust consumer depends on this one package and writes `id::` paths for the whole split family: files, tags, events, sync, directory, worlds, the command layer, and — under the `web` feature — the web server.

One scope note belongs at the front. The crate's self-description once lagged the split: the root `Cargo.toml` description and the `src/lib.rs` title both read "A peer-to-peer file sharing CLI built with Iroh" while the compiled surface also includes a sandboxed world runtime, a home-server directory, group encryption, and a currency registry (disagreement LIB-13), and the `src/lib.rs` doc header presented the pre-split single-crate architecture (disagreement LIB-3). Both are resolved in the source: the description now reads "Peer-to-peer platform and Rust facade built with Iroh", the title is "ID — peer-to-peer platform and Rust facade", and the header's Facade modules section names the workspace crates the facade re-exports and states that the `cli`, `commands` and `repl` paths are provided by `id-cli`. This chapter documents the code as it stands. The header does carry one load-bearing piece of current documentation: the family-wide signing contract ("sign only what receipt would accept", design #6487, audit #6488) with its four decidability classes — (a) intrinsic, (b) signer-relative, (c) seam-extended, (d) receiver-state.

## The facade's own 42 modules

These are `pub mod` declarations with code in `pkgs/id/src/`. Feature gates are noted; unmarked modules are unconditional.

| Module                   | Gate          | Content                                                                                                                                                                                                                                                                                                                                 |
| ------------------------ | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `artifact`               | `world-state` | Shim over the split artifact owners                                                                                                                                                                                                                                                                                                     |
| `backup`                 | —             | Backup and restore                                                                                                                                                                                                                                                                                                                      |
| `bench_ack_mode`         | —             | Benchmark-only journal ack mode selector (#557); the production default stays `JournalAckMode::Sync`                                                                                                                                                                                                                                    |
| `bench_only_filter`      | —             | Benchmark-only `--only` selector validation for `world_bench` (#20444): an unknown name is rejected with exit 2 and the list of valid names; nothing outside the bench calls it                                                                                                                                                         |
| `blob_gate`              | —             | Blob gate at its historical path, over `id-store` / `id-groups` / `id-worlds` owners                                                                                                                                                                                                                                                    |
| `boards`                 | `world-state` | Game posts; runs guest packages through `id::sandbox`                                                                                                                                                                                                                                                                                   |
| `composition`            | —             | Feature-composition catalogue parsing, canonical CBOR + BLAKE3 identity computation, and `--version` stamping (#14056)                                                                                                                                                                                                                  |
| `conversion`             | —             | Format conversion                                                                                                                                                                                                                                                                                                                       |
| `currency`               | —             | Currency surface; composes `id-currency-registry`                                                                                                                                                                                                                                                                                       |
| `currency_poc`           | —             | TigerBeetle proof-of-concept harness for #2289                                                                                                                                                                                                                                                                                          |
| `device_bridge`          | —             | Device bridge                                                                                                                                                                                                                                                                                                                           |
| `didit`                  | —             | The did-it counted view                                                                                                                                                                                                                                                                                                                 |
| `encryption`             | `world-state` | Encryption at its historical path                                                                                                                                                                                                                                                                                                       |
| `envelope_net`           | `world-state` | Envelope networking, over `id-sync` owners                                                                                                                                                                                                                                                                                              |
| `envelope_outbox`        | `world-state` | Envelope outbox, over `id-sync` owners                                                                                                                                                                                                                                                                                                  |
| `fileops`                | —             | File operations at their historical path, over `id-sync`                                                                                                                                                                                                                                                                                |
| `foreign_libsql`         | —             | Foreign libSQL access                                                                                                                                                                                                                                                                                                                   |
| `grant_service`          | —             | Grant service                                                                                                                                                                                                                                                                                                                           |
| `grants`                 | —             | Grants                                                                                                                                                                                                                                                                                                                                  |
| `graph`                  | —             | Portable local graph host for the main ID binary and native apps: a store is one caller-authorized scope, and a graph plan can add descriptors within it but cannot select a store, read a file or fetch bytes; it re-exports `id_core::portable_graph` (see [The graph family: portable graph collections](../reference/cli-graph.md)) |
| `groups`                 | —             | Group facade: `src/groups/mod.rs` re-exports from `id_events::groups`, `id_groups::groups`, and `id_worlds::groups::worlds`                                                                                                                                                                                                             |
| `hosted_binding`         | —             | Hosted-edition binding ceremony                                                                                                                                                                                                                                                                                                         |
| `hosted_export`          | —             | Hosted export                                                                                                                                                                                                                                                                                                                           |
| `hosted_freeze`          | —             | Source freeze acknowledgement gate: the #3404 write fence — no export without the source's freeze acknowledgement                                                                                                                                                                                                                       |
| `hosted_ingest`          | —             | Hosted ingest                                                                                                                                                                                                                                                                                                                           |
| `hosted_migration`       | —             | Fenced jurisdiction migration control plane: the pure phase state machine behind the #3404 runbook                                                                                                                                                                                                                                      |
| `hosted_registry`        | —             | Trusted HTTP client for the hosted Worker's central account and binding registry (#21818); it sends only public identity, binding, and signature fields and refuses clear-text remote URLs (loopback HTTP is allowed for local tests)                                                                                                   |
| `hosted_transfer`        | —             | Verified resumable user-store transfer and safe source cleanup over the migration control plane (#3402)                                                                                                                                                                                                                                 |
| `hosted_world_partition` | —             | Partition-scoped world routing guard: `(jurisdiction, name)` lookup with no cross-partition existence oracle (#3898)                                                                                                                                                                                                                    |
| `pull_policy`            | —             | Pull policy at its historical path, over `id-events`                                                                                                                                                                                                                                                                                    |
| `references`             | —             | References                                                                                                                                                                                                                                                                                                                              |
| `serve_proxy`            | —             | Serve proxy                                                                                                                                                                                                                                                                                                                             |
| `serve_proxy_broker`     | —             | Runtime frame handling for an authenticated serve-proxy broker leg: the connection acceptor supplies the leg's identity (a RESUME frame never supplies or overrides it), and restored streams replay through the same credit accounting and scheduling path as new DATA                                                                 |
| `serve_proxy_keepalive`  | —             | Serve-proxy keepalive and idle timeouts: pure timing state machines over an injected clock (#14918)                                                                                                                                                                                                                                     |
| `serve_proxy_leg`        | —             | Serve-proxy transport leg establishment (#14918)                                                                                                                                                                                                                                                                                        |
| `serve_proxy_mux`        | —             | Serve-proxy mux: per-leg credit accounting over the codec's `CreditWindow` primitive (#8970, #14918)                                                                                                                                                                                                                                    |
| `serve_proxy_route`      | —             | Live per-leg routing joining mux credit accounting to frame scheduling                                                                                                                                                                                                                                                                  |
| `serve_proxy_resume`     | —             | Serve-proxy DATA replay state: opaque frames retained per stream until the peer reports its highest contiguous delivered sequence, bounded by the per-stream and per-connection credit windows (#14918, decision #5792 §5)                                                                                                              |
| `serve_proxy_scheduler`  | —             | Priority and round-robin scheduling for serve-proxy DATA frames (#14918)                                                                                                                                                                                                                                                                |
| `serve_proxy_session`    | —             | Serve-proxy session tokens and signed RESUME validation: an all-or-nothing check binding the token, the leg's authenticated identity and an Ed25519 signature over the delivered-up-to vector (#14918, decision #5792 §5)                                                                                                               |
| `store_traits`           | —             | Store traits at their historical path, over `id-store`                                                                                                                                                                                                                                                                                  |
| `structured_logging`     | —             | Structured logging configuration                                                                                                                                                                                                                                                                                                        |

The binary entry point `src/main.rs` also stays in this package and consumes the library through `id::` paths exactly like an external consumer.

## The re-export surface

Each module below becomes available at the `id::` path shown. Feature gates are noted; unmarked items are unconditional.

From `id-core`: `abuse`, `access`, `admission_gate`, `connectivity`, `discovery`, `frames`, `holders`, `membership`, `migration_control`, `rejection`, `residency`, `sync_method`, `tuple`, `waiting`; plus `petname` and `world_presentation` under `world-state`, and `qr` under `web`.

From `id-events`: `attestation`, `event_store`, `event_sync`, `idset`, `local_claims`, `local_events`; plus `events_admission` (the `id_events::admission` module, renamed at the facade to disambiguate it from `id_store::admission`).

From `id-store`: `admission`, `chain`, `chat`, `chat_anchor`, `documents`, `issuer_rotation`, `media`, `note_links`, `notes`, `search`, `store`, `tag_claims`, `tag_index`, `tags`, `turso`; plus `session_checkpoint` under `world-state`.

From `id-sync`: `chained_message`, `dht`, `log_sync`, `transfer`; plus `sync_admission` (the `id_sync::admission` module, renamed at the facade to disambiguate it from `id_store::admission`) and `world_dht` under `dht`. The `dht` module itself is feature-built inside `id-sync`.

From `id-directory`: `keyset`, `invite`, `invites` unconditionally; `directory`, `directory_auth`, `directory_log`, `directory_mail`, `directory_view`, and `seitan` under `world-state`.

From `id-caps`: `world_caps`, `world_limits`, and `world_manifest` under `world-state`.

From `id-worlds`: `world_compile`, `world_hub`, and `input_framing` unconditionally; `program_bundle`, `release_preflight`, `shell_contract`, `shell_listing`, `world`, `world_cache`, `world_doctor`, `world_fixture`, `world_native`, `world_net`, `world_records`, `world_replication_net`, `world_session`, `world_store` under `world-state`; `guest_burn`, `sandbox`, and `world_dev` under `sandbox-exec`; `world_ssh` under `ssh`.

From `id-cli`, in one block: `aliases`, `app_manifest`, `chat_presence`, `cli`, `commands`, `helpers`, `local`, `match_audit`, `meta_client`, `protocol`, `publications`, `publications_runtime`, `repl`, `server_config`.

From `id-web`: the whole crate as `id::web`, under the `web` feature only.

An earlier documentation disagreement (LIB-6) is resolved: `ARCHITECTURE.md` once listed the root's `id-core` re-exports as 12 modules and concluded that modules not re-exported by `id` were internal to the workspace, whereas the facade also re-exports `id-core`'s `admission_gate`, `migration_control`, `petname`, `world_presentation`, and feature-gated `qr`, and 94 sub-crate modules across nine sub-crates in `src/lib.rs` (plus `id-groups` via `src/groups/mod.rs`). `ARCHITECTURE.md` now lists those modules and points to `src/lib.rs` as the authoritative public/internal line.

## Item-level re-exports

Beyond whole modules, `src/lib.rs` re-exports individual items as the convenience surface:

- From `id_core::discovery`, 18 items: `ANNOUNCE_INTERVAL`, `DEFAULT_TOPIC`, `DEFAULT_TOPIC_SECRET`, `Defaults`, `DefaultsMode`, `DefaultsProvenance`, `DefaultsSource`, `MAX_PEER_NAME_BYTES`, `MAX_PEERS`, `PeerAnnouncement`, `PeerDiscovery`, `PeerInfo`, `ResolvedConfig`, `STALE_CHECK_INTERVAL`, `STALE_THRESHOLD`, `defaults`, `defaults_provenance`, `resolve_config`. Note that `id::ResolvedConfig` is the discovery type from `id-core`. A second type with the same name, `id_config::ResolvedConfig`, exists in the workspace and is not exposed at `id::`.
- From `id_cli::cli`: `Cli`, `Command`, `KeyCommand`, `KeysetCommand`, `TagCommand`.
- From `id_cli::commands`: `PeekOptions`, `PeersOptions`, `ReplContext`, `ReplContextInner`, `SearchOptions`, `ServeInfo`, `ServeOptions`, and the functions `cmd_find`, `cmd_find_matches`, `cmd_get_local`, `cmd_get_multi`, `cmd_get_one`, `cmd_get_one_remote`, `cmd_gethash`, `cmd_id`, `cmd_list`, `cmd_list_remote`, `cmd_migrate_tags`, `cmd_peek`, `cmd_peers`, `cmd_put_hash`, `cmd_put_local_file`, `cmd_put_local_stdin`, `cmd_put_multi`, `cmd_put_one`, `cmd_put_one_remote`, `cmd_search`, `cmd_send`, `cmd_serve`, `cmd_serve_with_protocol`, `cmd_show`, `cmd_tag`, `create_local_client_endpoint`, `create_serve_lock`, `get_serve_info`, `is_process_alive`, `remove_serve_lock`.
- From `id_cli::helpers`: `download_output_path`, `parse_get_spec`, `parse_put_spec`, `print_match_cli`, `print_match_repl`, `print_matches_cli`.
- From `id_cli::protocol`: `match_kind`, `FindMatch`, `MatchKind`, `MetaProtocol`, `MetaRequest`, `MetaResponse`, `TaggedMatch`.
- From `id_cli::repl`: `run_repl`.
- From `id_store::store`: `StoreType`, `load_or_create_keypair`, `open_store`.
- Constants: `CLIENT_KEY_FILE`, `KEY_FILE`, `SERVE_LOCK` from `id-core`; `STORE_PATH` from `id-store`; `META_ALPN` from `id-sync::protocol`.
- Functions: `to_absolute`, `parse_stdin_items`, `read_input`, `export_blob` from `id-cli`; `is_node_id` from `id-core`.

## What the facade does not expose

Of the workspace's 38 sub-members, the facade exposes modules from 10 sub-crates at `id::` paths (the 9 listed above plus `id-groups` via `src/groups/mod.rs`). Nothing from the remaining 28 sub-members is re-exported at `id::` paths: `id-config` (a dev-dependency of the facade only), `id-currency-registry` (consumed internally across `src/currency/` under its own crate path), `id-grants`, `id-wire`, `id-pcap`, `id-render`, `id-import-notion`, `id-import-local`, `id-import-atproto`, `id-client`, `id-pg`, `id-store-postgres` (optional behind `postgres-profile`), `id-platform-html`, `id-platform-gopher`, `id-platform-gemini`, `id-bridge-irc`, `id-transport-nats`, `id-native-shell`, `id-hw-shell`, `id-tui-shell`, `id-android-remote`, `id-bevy-bridge`, `id-bevy-presenter`, `id-firmware`, and the four flock crates (`flock-component-contract`, `id-flock-avian`, `id-flock-comparison`, and `id-flock-rapier-replay`). A library consumer who wants those names the crates directly. The facade's role as the unified public surface holds for the split family, not for these sub-members.

An earlier documentation disagreement (LIB-15) is resolved: the `dht` feature comment in the root `Cargo.toml` used to state that `src/dht.rs` decides per server. It now states the implementation is in `id-sync` with the command wiring in `id-cli`, and no `src/dht.rs` exists in the facade; the module is `crates/id-sync/src/dht.rs`, re-exported as `id::dht`.

## Features

- `default = ["world-state", "sandbox-exec"]`.
- `world-state` forwards to `id-core/world-state`, `id-worlds/world-state`, and `id-cli/world-state`, plus `dep:num-bigint`.
- `sandbox-exec` forwards to `world-state`, `id-core/sandbox-exec`, `id-caps/sandbox`, `id-worlds/sandbox-exec`, and `id-cli/sandbox-exec`.
- `world` and `sandbox` are compatibility aliases for `world-state` and `sandbox-exec`.
- `ssh` forwards to `world-state`, `id-worlds/ssh`, and `id-cli/ssh`.
- `web` forwards to `world-state`, `dep:id-web`, `id-core/web`, and `id-cli/web`.
- `dht` forwards to `id-sync/dht` and `id-cli/dht`.
- `currency-poc-tb` adds the optional `tigerbeetle` dependency, the official TigerBeetle Rust client, for the #2289 live-cluster proof of concept.
- `currency-registry-postgres` forwards to `id-currency-registry/postgres`, explicitly opting in to the durable currency-registry Postgres adapter; ordinary `id` builds keep Postgres out of their dependency graph.
- `postgres-profile` forwards to `dep:id-store-postgres`, explicitly opting in to the V4 Postgres record-store capability profile (#10175) without adding a Postgres client dependency; gates `tests/postgres_conformance.rs`.

## Dependents

Four production consumers depend on the facade from outside the split family: `id-native-shell`, `id-hw-shell`, `id-tui-shell` and `id-firmware`, each with `default-features = false, features = ["world"]` (see [Guest apps and shells as consumers](guests-and-shells.md)). Inside the workspace, `id-store` dev-depends on the facade: its `store_traits` tests run against the real `EventStore`, and a comment at `crates/id-store/Cargo.toml` in the `[dev-dependencies]` section states that production code in `id-store` never names the facade. Direct-crate-path use inside the facade's own `src/` runs the other way: mentions of `id_<crate>::` count `id-core` 114, `id-currency-registry` 63, `id-store` 40, `id-worlds` 28, `id-events` 20, `id-cli` 19, `id-sync` 15, `id-directory` 11, `id-groups` 9, `id-caps` 7, and `id-grants` 2.

## Embedding examples from real call sites

The shipped binary is the first example. `pkgs/id/src/main.rs:10-15`:

```rust
use id::{Cli, Command, PeekOptions, PeersOptions, SearchOptions,
         ServeOptions, cmd_find, cmd_get_multi, cmd_gethash, cmd_id,
         cmd_list, cmd_migrate_tags, cmd_peek, cmd_peers, cmd_put_hash,
         cmd_put_multi, cmd_search, cmd_serve_with_protocol, cmd_show,
         cmd_tag, run_repl,
         serve_proxy_broker::{SERVE_PROXY_ALPN, ServeProxyProtocol}};
```

The same file calls `id::cli::normalize_args(std::env::args_os())` at line 209, reads structured-logging configuration through `id::structured_logging::{LogConfig, LogFormat}` at lines 99–100, and calls the `id-core` discovery module by its direct crate path at line 195: `let provenance = id_core::discovery::defaults_provenance();`.

The documented quick-start in the `src/lib.rs` header is the embedding form for the store: `open_store(false).await?`, then `store.as_store().blobs().add_bytes(…)` and `store.as_store().tags().set(…)`. All three entry points — `open_store`, `StoreType`, and `load_or_create_keypair` — reach the consumer through the facade's re-exports from `id_store::store`.

A world example comes from the facade's own game-post path. `pkgs/id/src/boards.rs:1624-1627` compiles and runs a guest package through the facade's `id::sandbox` re-export of `id_worlds::sandbox`:

```rust
let sandbox = crate::sandbox::Sandbox::compile(
    package_bytes,
    crate::sandbox::SandboxLimits::default(),
)?;
```

The integration test `pkgs/id/tests/first_app_poc.rs:33-45` composes three crates through facade paths in one import block — `id::{chain::{sign, ChainExt, Event}, documents::{DocumentRef, DOCUMENT_KIND}, event_store::{EventStore, Ingest}, idset::…, tag_claims::{TagOp, SET_KIND}, waiting::…}` — and builds the counted did-it view from `id-events` and `id-store` parts with no new protocol code. In total, `use id::` occurs 2479 times under `pkgs/id/tests/`, which is the strongest evidence that the re-export list above is the real public API.
## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for capability wants, manifests, and provider contracts re-exported through the facade.
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary compiled and executed via `id::sandbox`.
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC, plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
