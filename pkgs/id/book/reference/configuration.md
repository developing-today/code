# Configuration and environment

Source: https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-config/src/lib.rs, https://github.com/developing-today/code/blob/main/pkgs/id/config/id-config-v1.schema.json, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-cli/src/server_config/mod.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-core/src/defaults.json

ID has five distinct configuration surfaces, and they are not interchangeable:

| Surface                          | Form                                    | Who reads it                                       |
| -------------------------------- | --------------------------------------- | -------------------------------------------------- |
| Environment variables            | Process environment, 125 named variables | The `id` binary, its crates, benches and tests     |
| The `id-config` v1 document      | JSON, parsed in memory                  | The `id-config` crate; no file location, no loader |
| The server-config file           | TOML, operator-chosen path              | `id serve --server-config <path>`                  |
| Embedded `defaults.json`         | JSON, compiled into the binary          | Serve/peers discovery and web bindings             |
| `[interfaces.web]` in `app.toml` | TOML, per app                           | The web layer, for one app's route and socket      |

## Environment variables: the complete table

125 named variables are read across the tree: **56 production/build**, **46 bench**, **23 test**. The production set is given in full below, with read site and the behaviour when the variable is unset. Bench and test variables are summarised by family. Hosted-Worker bindings, one dynamic credential scheme, and eight variables the process _writes_ follow the tables; none of those are counted in the 125.

### Production and build variables (56)

| #   | Name                                  | Read site                                                                                                          | Default behaviour when unset                                                                                                                                                                                                                                                                                      |
| --- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `ID_WEB_TOKEN`                        | clap env for `--web-token`, `crates/id-cli/src/cli/mod.rs`                                                         | No web gate token; the web UI is ungated (and `serve` warns). See [The web UI: pages and HTTP API](web-ui.md).                                                                                                                                                                                                    |
| 2   | `ID_WEB_COOKIE_SECURE`                | clap env for `--web-cookie-secure`, `cli/mod.rs`                                                                   | `false`.                                                                                                                                                                                                                                                                                                          |
| 3   | `ID_WEB_MAX_IDENTITIES`               | `crates/id-web/src/identity.rs` (`MAX_IDENTITIES_ENV`)                                                             | `10000`. The value `none` means unbounded. `0` or an unparsable value warns and falls back to `10000`.                                                                                                                                                                                                            |
| 4   | `ID_WORLD_ADMIN_TOKEN`                | clap env in `cli/mod.rs` and throughout `cli/world.rs` (values hidden)                                             | World admin frames and invites are disabled unless the flag is given.                                                                                                                                                                                                                                             |
| 5   | `ID_WORLD`                            | clap env in `cli/world.rs`, on many subcommands                                                                    | Unset. One subcommand (`world replica`) defaults it to `lobby`.                                                                                                                                                                                                                                                   |
| 6   | `ID_WORLD_CAPABILITY`                 | clap env in `cli/world.rs` (values hidden)                                                                         | The capability must come from the `--capability` flag.                                                                                                                                                                                                                                                            |
| 7   | `ID_WORLD_SOURCE_ONLY`                | clap env for `--world-source-only`, `cli/mod.rs`                                                                   | `false`.                                                                                                                                                                                                                                                                                                          |
| 8   | `ID_GALLERY_DIR`                      | clap env in `cli/mod.rs` and `cli/gallery.rs`                                                                      | No gallery is served.                                                                                                                                                                                                                                                                                             |
| 9   | `ID_GALLERY_ACCEPT_PUBLISH`           | clap env, `cli/mod.rs`                                                                                             | `false`. Requires a gallery directory.                                                                                                                                                                                                                                                                            |
| 10  | `ID_ROC_BIN`                          | clap env in `cli/mod.rs` and `cli/world.rs`; `env::var` in `id-web` world bridge, `id-worlds` compile, and `serve` | Falls back to a `roc` binary found on `PATH` or in roc-home candidates.                                                                                                                                                                                                                                           |
| 11  | `ID_ROC_PLATFORM`                     | clap env in `cli/mod.rs` and `cli/world.rs`; `env::var` in world commands and `serve`                              | Falls back to `./examples/roc-world`.                                                                                                                                                                                                                                                                             |
| 12  | `ID_WORLD_COMPILE_CACHE_DIR`          | `crates/id-cli/src/commands/serve.rs`                                                                              | Unset or empty: the shared compiled-world cache is disabled. The cache is opt-in.                                                                                                                                                                                                                                 |
| 13  | `ID_WORLD_COMPILE_CACHE_LRU_BYTES`    | `commands/serve.rs`                                                                                                | The `id-worlds` cache default, 2 GiB. An unparsable value falls back to the default.                                                                                                                                                                                                                              |
| 14  | `ID_APPS_DIR`                         | clap env for `--apps-dir`, `cli/mod.rs`; `commands/serve/protocols.rs` (`var_os`)                                  | Falls back to `./apps` / the built-in apps root.                                                                                                                                                                                                                                                                  |
| 15  | `ID_PUBLICATIONS_FILE`                | `crates/id-cli/src/publications.rs` (`var_os`)                                                                     | Falls back to the default publications file path.                                                                                                                                                                                                                                                                 |
| 16  | `ID_SHELL_FILE_READ_ROOT`             | `crates/id-native-shell/src/main.rs`                                                                               | Unset (default): `client.file.read` is not registered, offered, or executed. Setting it to a directory opts in for that session's world under `LocalBounds::DESIGN_DEFAULT` and acknowledges returned bytes become journaled world data. See [id-native-shell](native-shell.md).                                  |
| 17  | `RUST_LOG`                            | `src/main.rs`                                                                                                      | When no CLI log level or logging env var is set, the filter defaults to `warn` plus noisy-module filters (`resolve_log_level` in `src/main.rs`). Log-level resolution order is in [The id command line](cli.md).                                                                                                  |
| 18  | `LOG_LEVEL`                           | `src/main.rs`                                                                                                      | Participates in log-level resolution; unset means ignored.                                                                                                                                                                                                                                                        |
| 19  | `DEBUG`                               | `src/main.rs`                                                                                                      | A truthy value raises the log level in resolution; unset means ignored.                                                                                                                                                                                                                                           |
| 20  | `ID_LOG_FORMAT`                       | `src/main.rs` (structured logging)                                                                                 | Historical plain-text stderr logging. Recognised values: `text`, `json`.                                                                                                                                                                                                                                          |
| 21  | `ID_LOG_FILE`                         | `src/main.rs`                                                                                                      | No log file.                                                                                                                                                                                                                                                                                                      |
| 22  | `ID_LOG_FILE_LEVEL`                   | `src/main.rs`                                                                                                      | The log file uses the main level.                                                                                                                                                                                                                                                                                 |
| 23  | `ID_LOG_TZ`                           | `src/main.rs`                                                                                                      | The default timestamp timezone.                                                                                                                                                                                                                                                                                   |
| 24  | `HOME`                                | `id-worlds` compile, world commands, CLI integration test helper                                                   | Used for roc-home candidates and home resolution; the test falls back to `/home/user`.                                                                                                                                                                                                                            |
| 25  | `PATH`                                | `id-worlds` compile and world doctor (`split_paths`)                                                               | An empty path list.                                                                                                                                                                                                                                                                                               |
| 26  | `TIGERBEETLE_POC_BINARY`              | `src/currency_poc/harness.rs` (`BINARY_ENV`, `var_os`)                                                             | Proof-of-concept harness only: no external TigerBeetle binary.                                                                                                                                                                                                                                                    |
| 27  | `CARGO_MANIFEST_DIR`                  | `build.rs`, plus compile-time `env!` in tests and helpers                                                          | `"."`.                                                                                                                                                                                                                                                                                                            |
| 28  | `CARGO_FEATURE_WEB`                   | `build.rs`                                                                                                         | Unset means the web feature is off and the build script skips the web asset step.                                                                                                                                                                                                                                 |
| 29  | `PROFILE`                             | `build.rs`                                                                                                         | `""`.                                                                                                                                                                                                                                                                                                             |
| 30  | `ID_HOSTED_URL`                       | clap env for `--url` of the `hosted` group, `crates/id-cli/src/cli/hosted.rs`                                      | Required (flag or env) for every `id hosted` command. `http://` is accepted only for `localhost`, `127.0.0.1`, or `[::1]`. See [The hosted group](cli-groups-identity.md).                                                                                                                                        |
| 31  | `ID_HOSTED_BINDING`                   | clap env for `--binding` of the `hosted` group, `crates/id-cli/src/cli/hosted.rs`                                  | Required (flag or env): the binding id, 32 lowercase hex characters.                                                                                                                                                                                                                                              |
| 32  | `ID_WORLD_SSH_KITTY_KEYBOARD`         | `env::var` in `crates/id-cli/src/commands/serve.rs`                                                                | Off. `1` or `true` (case-insensitive) enables kitty keyboard negotiation (kitty-disambiguate-v1) for the world SSH serve path; every other world keeps legacy input semantics.                                                                                                                                    |
| 33  | `ID_WORLDS_MODULE_CACHE_DIR`          | `var_os` in `crates/id-worlds/src/sandbox.rs` (`MODULE_CACHE_ENV`)                                                 | A per-machine directory under the OS temp dir. The guest-module compilation cache lives there, bounded at 512 MiB with oldest-first eviction. The value `off` disables the cache; any other value names the directory — hosts that want the cache to survive reboots point it at a durable per-machine directory. |
| 34  | `ID_WEB_MAX_BLOB_UPLOAD_BYTES`        | `crates/id-web/src/lib.rs` (`MAX_BLOB_UPLOAD_BYTES_ENV`)                                                           | `4 GiB` (`DEFAULT_MAX_BLOB_UPLOAD_BYTES`) per streamed `POST /api/blobs/upload` request (#27932). Set to `none` to disable the byte cap; otherwise a positive byte count.                                                                                                                                         |
| 35  | `ID_WEB_MAX_IN_FLIGHT_BLOB_UPLOADS`   | `crates/id-web/src/lib.rs` (`MAX_IN_FLIGHT_BLOB_UPLOADS_ENV`)                                                      | `16` (`DEFAULT_MAX_IN_FLIGHT_BLOB_UPLOADS`) concurrent in-flight streamed blob uploads across all sources (#27932).                                                                                                                                                                                               |
| 36  | `ID_WEB_BLOB_UPLOAD_RATE_LIMIT`       | `crates/id-web/src/lib.rs` (`BLOB_UPLOAD_RATE_LIMIT_ENV`)                                                          | `120` (`DEFAULT_BLOB_UPLOAD_RATE_LIMIT`) streamed uploads per source within the rate window before `POST /api/blobs/upload` refuses with HTTP 429 (#27932).                                                                                                                                                       |
| 37  | `ID_WEB_BLOB_UPLOAD_RATE_WINDOW_SECS` | `crates/id-web/src/lib.rs` (`BLOB_UPLOAD_RATE_WINDOW_SECS_ENV`)                                                    | `60` seconds (`DEFAULT_BLOB_UPLOAD_RATE_WINDOW`). Setting `0` disables per-source rate limiting.                                                                                                                                                                                                                  |
| 38  | `ID_SCOPED_FS_ROOT`                   | `crates/id-web/src/default_home/mod.rs` (`var_os`)                                                                 | Unset: no scoped filesystem root is bound for the default-home web surface.                                                                                                                                                                                                                                       |
| 39  | `ID_SSH_EXPECTED_FP`                  | `crates/id-web/src/default_home/mod.rs` (`env::var`)                                                               | Unset or empty: no explicit expected SSH host-key fingerprint override is configured on the default-home surface.                                                                                                                                                                                                 |
| 40  | `ID_GEMINI_TOFU_PINS`                 | `crates/id-web/src/default_home/mod.rs` (`env::var`)                                                               | Unset: no extra pre-seeded Gemini TOFU pins. When set, comma- or semicolon-separated `host:port=fingerprint` entries are merged into the default-home TOFU pin map.                                                                                                                                               |
| 41  | `ID_PUBLIC_RELAY`                     | `crates/id-cli/src/commands/serve.rs`, `peers.rs`, `serve/discovery_wiring.rs` (`var_os`)                          | Unset: uses the default relay policy. When set to a custom relay URL, overrides public address lookup; conflicts with `--no-relay` / disabled relays and is required whenever `ID_DHT_BOOTSTRAP` is set.                                                                                                          |
| 42  | `ID_DHT_BOOTSTRAP`                    | `crates/id-cli/src/commands/serve.rs`, `peers.rs`, `bin/id-discover.rs`, `serve/discovery_wiring.rs` (`var_os`); `crates/id-sync/src/dht/directory.rs` (`dht::directory::network()`, `env::var`) | Unset: default Mainline DHT bootstrap behaviour. Setting custom Mainline seeds requires `--dht`, `ID_PUBLIC_RELAY`, and (for `dht::directory::network()` / `world_dht::Network::new`) `ID_DHT_INDEX`, with at most 16 non-zero, non-unspecified `IPv4:port` entries (otherwise startup refuses fail-closed). |
| 43  | `ID_PUBLIC_SERVICES`                  | `crates/id-sync/src/dht/directory.rs` (`var_os`)                                                                   | Unset: no DHT public service directory is installed. When set to a comma-separated list of service names, opts the server into announcing those services via `dht::directory::install`.                                                                                                                           |
| 44  | `ID_TENANCY_REGISTRY_URL`             | `pkgs/id/src/hosted_registry.rs` (`CentralRegistryClient::from_env`)                                               | Unset: `CentralRegistryClient::from_env()` fails closed with `CentralRegistryError::InvalidConfiguration`. Required alongside `ID_TENANCY_REGISTRY_WRITE_TOKEN` for hosted initial-binding registration.                                                                                                          |
| 45  | `ID_TENANCY_REGISTRY_WRITE_TOKEN`     | `pkgs/id/src/hosted_registry.rs` (`CentralRegistryClient::from_env`)                                               | Unset: `CentralRegistryClient::from_env()` fails closed with `CentralRegistryError::InvalidConfiguration`. Bearer write token paired with `ID_TENANCY_REGISTRY_URL`.                                                                                                                                              |
| 46  | `ID_HTML_PORT`                        | clap env for `--html-port`, `crates/id-cli/src/cli/mod.rs`                                                         | Unset: standalone zero-WASM semantic HTML (`roc-html`) listener is disabled. `0` lets the OS assign an ephemeral port, bound to `--bind`.                                                                                                                                                                         |
| 47  | `ID_GOPHER_PORT`                      | clap env for `--gopher-port`, `crates/id-cli/src/cli/mod.rs`                                                       | Unset: standalone RFC 1436 Gopher (`roc-gopher`) listener is disabled. `0` lets the OS assign an ephemeral port, bound to `--bind`.                                                                                                                                                                               |
| 48  | `ID_GEMINI_PORT`                      | clap env for `--gemini-port`, `crates/id-cli/src/cli/mod.rs`                                                       | Unset: standalone TLS Gemini (`roc-gemini`) listener is disabled. `0` lets the OS assign an ephemeral port, bound to `--bind`.                                                                                                                                                                                    |
| 49  | `ID_TELNET_PORT`                      | clap env for `--telnet-port`, `crates/id-cli/src/cli/mod.rs`                                                       | Unset: standalone RFC 854/1073/1091 Telnet (`roc-telnet`) listener is disabled. `0` lets the OS assign an ephemeral port.                                                                                                                                                                                         |
| 50  | `ID_TELNET_BIND`                      | clap env for `--telnet-bind`, `crates/id-cli/src/cli/mod.rs`                                                       | Falls back to `--bind`. Non-loopback binds are refused under `#13929 Q4` unless `--telnet-allow-encrypted-overlay` is explicitly set.                                                                                                                                                                             |
| 51  | `ID_TELNET_ALLOW_ENCRYPTED_OVERLAY`   | clap env for `--telnet-allow-encrypted-overlay`, `crates/id-cli/src/cli/mod.rs`                                    | `false`. Opts in to non-loopback plaintext Telnet binds/peers when running inside an encrypted overlay tunnel (`#13929 Q4`).                                                                                                                                                                                      |
| 52  | `ID_TELNET_LINE_MODE`                 | clap env for `--telnet-line-mode`, `crates/id-cli/src/cli/mod.rs`                                                  | `false`. Runs the standalone Telnet listener in escape-free NVT line mode (zero `0x1B` bytes).                                                                                                                                                                                                                    |
| 53  | `ID_TELNET_APP`                       | clap env for `--telnet-app`, `crates/id-cli/src/cli/mod.rs`                                                        | Unset: no fixed initial `roc-telnet` app ID selected for newly connected Telnet sessions.                                                                                                                                                                                                                         |
| 54  | `ID_ATLAS_URL`                        | clap env for `id atlas --url`, `crates/id-cli/src/cli/atlas.rs`                                                    | Defaults to `https://atlas-search.developing-today.workers.dev` (`DEFAULT_ATLAS_URL`, #31062); `http://` is accepted only on localhost or 127.0.0.1.                                                                                                                                                             |
| 55  | `ID_ATLAS_TOKEN`                      | clap env for `id atlas --token`, `crates/id-cli/src/cli/atlas.rs`                                                  | Unset: no bearer gate token supplied unless `--token` is passed (`atlas.search-worker-gate-token`, #31062).                                                                                                                                                                                                       |
| 56  | `ID_DHT_INDEX`                        | `crates/id-sync/src/dht/directory.rs` (`dht::directory::network()`, `env::var`); wired by `pkgs/id/nix/id-module.nix` | Unset: discovers the UDP address-index servers via `pkarr_fallback::discover` when `ID_DHT_BOOTSTRAP` is also unset. When set, comma-separated `IPv4:port` entries (at most 16 non-zero, non-unspecified addresses) supply explicit UDP address-index servers; required whenever `ID_DHT_BOOTSTRAP` supplies explicit Mainline seeds (`world_dht::Network::new` fails closed with `explicit Mainline seeds require an address index`). |

Notes on the logging set: an unrecognised `ID_LOG_FORMAT` or `ID_LOG_TZ` value, or a log file that cannot be opened, warns on stderr and logging continues without that piece. Blank flag and environment values count as unset in log-level resolution.

### Bench variables (46), by family

All are read only by `benches/world_bench.rs` and its submodules under `benches/world_bench/` (plus `src/bench_ack_mode.rs` for the ack-mode helper).

| Family              | Variables                                                                                                                                                                                                                                                                          | Default behaviour                                      |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Guest burn / frames | `ID_BENCH_GUEST_BURN_CONCURRENCY`, `ID_BENCH_FRAME_EVENTS`                                                                                                                                                                                                                         | Helper-parsed; unset means the committed bench value.  |
| Provenance          | `ID_BENCH_MACHINE_CLASS` (default `fleet-laptop`), `ID_BENCH_GIT_SHA` (falls back to `GITHUB_SHA`, then a computed value), `GITHUB_SHA`, `ID_BENCH_TOOLCHAIN` (default `unknown`), `ID_BENCH_RESULTS` (default `results.jsonl`)                                                    | As stated.                                             |
| Many-worlds         | `ID_BENCH_MW_IDLE_WORLDS` (`1000`), `ID_BENCH_MW_ACTIVE_WORLDS` (`100`), `ID_BENCH_MW_EVENTS_PER_SECOND` (`20`), `ID_BENCH_MW_DURATION_SECS` (`10`), `ID_BENCH_MW_MAX_OPEN_WORLDS` (`HubLimits::default().max_open_worlds`, `256`), `ID_BENCH_MW_MAX_SESSIONS` (`HubLimits::default().max_sessions`, `1024`), `ID_BENCH_MW_GUEST_BURN_CONCURRENCY` (`RuntimeLimits::default().guest_burn_concurrency`, `0`), `ID_BENCH_MW_JOURNAL_ACK_MODE` (`sync` default; `batched`, `async` — read in `src/bench_ack_mode.rs`, used only by the bench) | Parsed by one helper with the stated literal defaults. |
| Stress              | `ID_BENCH_STRESS_TIER`, `ID_BENCH_STRESS_SEED`, `ID_BENCH_STRESS_OUT`, `ID_BENCH_STRESS_MEM_PART` (`all`), `ID_BENCH_STRESS_IDLE_WORLDS`, `ID_BENCH_STRESS_ACTIVE_WORLDS`, `ID_BENCH_STRESS_ACTIVE_EVENTS`, `ID_BENCH_STRESS_HOT_EVENTS`, `ID_BENCH_STRESS_HOT_MEMBERS`            | Parsed by one helper with a per-tier default.          |
| Hot world / replay  | `ID_BENCH_HWS_MEMBERS` (`64`), `ID_BENCH_HWS_SENDERS` (`8`), `ID_BENCH_HWS_INPUTS_PER_SECOND` (`20`), `ID_BENCH_HWS_DURATION_SECS` (`30`), `ID_BENCH_HWS_JOURNAL_ACK_MODE` (`batched` default; `sync`, `async`), `ID_BENCH_REPLAY_ENTRIES` (`1_000_000`)                               | Read in `benches/world_bench/load_workloads.rs` with the stated defaults. |
| Blob GC partition   | `ID_BENCH_GC_REQUIRE_ALL` (`0`; `1` requires all), `ID_BENCH_GC_BLOBS` (`10_240`, min `20`), `ID_BENCH_GC_PARTITION_TICKS` (`500`, min `20`), `ID_BENCH_GC_EVERY` (`50`, min `1`), `ID_BENCH_GC_GRACE_PCTS` (`25,50,100,200`, or `100` when `ID_BENCH_GC_REQUIRE_ALL=1`), `ID_BENCH_GC_LINK_MIB` (`1024`, min `1`) | Read in `benches/world_bench/blob_gc_partition.rs` (`--quick` uses reduced fixture sizes). |
| Graph query fanout  | `ID_BENCH_GQ_ASSERTIONS` (`10000,100000,1000000`), `ID_BENCH_GQ_QUERIES` (`40`, min `1`), `ID_BENCH_GQ_UNBOUNDED_MAX` (`100_000`)                                                                                                                                                 | Read in `benches/world_bench/graph_query_fanout.rs` (`--quick` uses `2000` assertions and `8` queries). |
| Namespace resolution | `ID_BENCH_NS_ENTRIES` (`1000,10000,100000`), `ID_BENCH_NS_QUERIES` (`200`, min `1`), `ID_BENCH_NS_BROWSES` (`5`, min `1`), `ID_BENCH_NS_ATTRIBUTED` (`20`, min `1`)                                                                                                                | Read in `benches/world_bench/namespace_resolution.rs` (`--quick` uses reduced counts). |
| WAN roundtrip       | `ID_BENCH_WAN_RENDEZVOUS` (required path), `ID_BENCH_WAN_DONE` (required path), `ID_BENCH_WAN_WAIT_SECS` (`1800`)                                                                                                                                                                 | Read in `benches/world_bench/roundtrip.rs`; host and client coordinate via the rendezvous/done files. |

### Test variables (23), by family

Read only in tests, test helpers, or test configuration. None affects a production run.

| Variables                                                                                                                               | Where                                                                                                                                                                                                                           |
| --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ID_FED_NODE_B`                                                                                                                         | `id-sync` substrate transport test; unset means the test peer B is absent.                                                                                                                                                      |
| `ID_PG_POSTGREST_URL`                                                                                                                   | `id-pg` PostgREST contract test; CI opts in explicitly, and a missing value is a hard failure there.                                                                                                                            |
| `BAKEOFF_RESULTS`                                                                                                                       | `id-store` graph-encoding bakeoff; unset means no results file is written.                                                                                                                                                      |
| `CARGO`                                                                                                                                 | `id-store` store-traits test; default `cargo`.                                                                                                                                                                                  |
| `SCREEN_PARITY_GENERATE`                                                                                                                | `id-core` screen parity test; unset means the parity corpus is not regenerated.                                                                                                                                                 |
| `ID_TEST_FAKE_SH`                                                                                                                       | `id-worlds` compile test helper, also set by `flake.nix`; unset means the real shell.                                                                                                                                           |
| `TERRITORY_WASM`                                                                                                                        | `id-worlds` sandbox test; unset means the test module is not loaded.                                                                                                                                                            |
| `ORBIT_WASM`                                                                                                                            | `id-worlds` Orbit Arcade host test (ignored by default); it names the built `rust-orbit` module.                                                                                                                                |
| `COLONY_WASM`                                                                                                                           | `id-worlds` Colony host test (ignored by default); it names the built `rust-colony` module.                                                                                                                                     |
| `ID_PARTITION_RELATIVE_TEST`                                                                                                            | `id-worlds` world-store partition-fence test; set by the test itself on its re-exec'd child process, which runs the bare-relative-path leg and returns.                                                                         |
| `ID_IDENTITY_PROBE_PATH`                                                                                                                | `id-web` identity tests; unset means the probe is not run.                                                                                                                                                                      |
| `WORKER_POC_REFERENCE_OUT`                                                                                                              | Worker PoC reference test; unset means the reference JSONL is not written.                                                                                                                                                      |
| `UPDATE_GOLDEN`                                                                                                                         | Shared-worlds spike golden test (`tests/shared_worlds_spike.rs`); set (any value) means the golden fixture is re-blessed instead of compared.                                                                                   |
| `PROPTEST_CASES`, `PROPTEST_RNG_SEED`                                                                                                   | Property tests; unset means the proptest default case count and a random seed.                                                                                                                                                  |
| `ID_BINARY`, `ID_TEST_EXAMPLES_DIR`, `ID_TEST_APPS_DIR`                                                                                 | CLI integration tests; unset means the built binary path and the in-tree examples/apps directories.                                                                                                                             |
| `ID_TUPLE_FUZZ_CASES`                                                                                                                   | Tuple property tests; unset means the default case count.                                                                                                                                                                       |
| `ID_E2E_WORLD_ADMIN_TOKEN`                                                                                                              | Playwright config (TypeScript); unset means the config-file fallback token.                                                                                                                                                     |
| `ID_E2E_BIN`                                                                                                                            | Playwright specs (`e2e/tests/`); unset means `../target/debug/id`.                                                                                                                                                              |
| `CHROMIUM_BIN`                                                                                                                          | IndexedDB conformance test (`browser/test/`, TypeScript); the first Chromium candidate tried — unset means `chromium`, `chromium-browser`, `google-chrome`, `google-chrome-stable` on `PATH`, and none found is a hard failure. |
| `UPDATE_EXPORT_FIXTURE`                                                                                                                 | Hosted-worker export test (TypeScript); unset means the fixture is not regenerated.                                                                                                                                             |
| Playwright runner variables: `TEST_PORT` (`4173`), `NIX_BUILD_TOP`, `PLAYWRIGHT_VM_TEST`, `CHROMIUM_BASE_URL`, `FIREFOX_BASE_URL`, `CI` | Read by `e2e/playwright.config.ts`, as coded there.                                                                                                                                                                             |

### Hosted-Worker bindings (not process environment)

The hosted Worker reads Cloudflare `Env` bindings, not process environment variables. At the front door (`src/worker.ts`, extending `CapabilitiesEnv` in `src/capabilities.ts` and `WorldBlobsEnv` in `src/world-blob-plane.ts`): the Durable Object namespaces `USERS`, `TENANT_OPS`, `PUBLIC_PLANE` and `BLOB_HOLDERS` (`BlobHolderDO`, #29536); the Workers for Platforms dispatch namespace `TENANT_WORKERS` plus per-tenant script bindings `TENANT_DB_ID` and `TENANT_DB`; the D1 registry `TENANCY_DB` and the transitional `HOSTED_DIRECTORY`; the per-jurisdiction R2 buckets `BLOBS_US`, `BLOBS_EU` and `BLOBS_FEDRAMP` (there is no single `BLOBS` binding) plus world-blob R2 buckets `WORLD_BLOBS_US`, `WORLD_BLOBS_EU` and `WORLD_BLOBS_FEDRAMP`; the optional `WORLD_SESSION_SERVICE` service binding with `WORLD_CALLER_CONTEXT_SECRET`, `WORLD_CALLER_CONTEXT_ISSUER` and `WORLD_CALLER_CONTEXT_AUDIENCE`; optional capability-probed bindings `QUEUES`, `ASSET_CDN_BASE_URL` and `R2_SIGNED_URL_SECRET`; and the string vars/secrets `FRONT_DOOR_CALLERS`, `MIGRATION_OPERATOR_TOKEN`, `REBIND_SERVICE_PUBLIC_KEY`, `TENANCY_REGISTRY_WRITE_TOKEN`, `USER_CEILING_BYTES`, `BLOB_HOLDER_GC` (`"live"` enables scheduled holder-shard deletion) and `REGISTRY_CACHE_TTL_MS` (bodyless data-plane cached registry routing TTL in ms, #29625). The UserDO adds `USER_REQUEST_CEILING`, `USER_REQUEST_WINDOW_SECONDS` and the bridge bounds `BRIDGE_WAITING_PER_AUTHOR`, `BRIDGE_WAITING_TOTAL`, `BRIDGE_WAITING_MAX_AGE_MS`; the TenantOpsDO adds `TENANT_DELETION_COOLING_OFF_MS`; the PublicPlaneDO adds the secrets `PUBLICATION_CAPABILITY_KEY` and `PUBLICATION_CDN_KEY`. Plus test-only `TEST_USERS`. They are specified in [The hosted Worker API](hosted-worker.md).

### The dynamic `env:<VAR>` credential scheme

One reader names no fixed variable. The `EnvCredentialResolver` in `src/foreign_libsql.rs` resolves any credential reference string of the form `env:<VAR>` from configuration, looking up `<VAR>` in the process environment. The variable name is data, not code, so no name can be listed for this reader. (Its own test uses `TEST_LIBSQL_TOKEN`.) A configuration that carries `env:MY_TOKEN` therefore reads the variable `MY_TOKEN` at resolve time; the secret value itself never appears in the configuration.

### Variables the process writes

Eight variables are set by ID, not read by it. When `id serve --world-mail-command <PROG>` runs a confirmation-mail command, the child process receives:

| Name              | Content                                      |
| ----------------- | -------------------------------------------- |
| `ID_MAIL_TO`      | The recipient address for that confirmation. |
| `ID_MAIL_SUBJECT` | The confirmation subject.                    |
| `ID_MAIL_BODY`    | The confirmation body.                       |

These are set in `crates/id-directory/src/directory_mail.rs` during construction of the child's environment.

A granted app run (the `/v1/runs` surface in [The web UI: pages and HTTP API](web-ui.md), §4.5) receives three more in its environment, set by the run spawner in `crates/id-web/src/runs.rs`. They are not in the runs `ENV_ALLOWLIST`, so a request cannot set them itself:

| Name                  | Content                                                                                                                               |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `ID_RUN_APP`          | The granted app's name.                                                                                                               |
| `ID_RUN_CAPABILITIES` | The capabilities granted to the run, comma-separated in manifest order (required first, then the optional ones the client requested). |
| `ID_RUN_CLIENT_KIND`  | The announced client kind of the run.                                                                                                 |

The `id-atlas-notes` launcher (`crates/id-core/src/bin/id-atlas-notes.rs`) sets two more when spawning the Atlas Notes app:

| Name                      | Content                                                                                     |
| ------------------------- | ------------------------------------------------------------------------------------------- |
| `ID_ATLAS_NOTES_CONTRACT` | Path to the running `id-atlas-notes` executable (`std::env::current_exe()`).                |
| `ID_ATLAS_NOTES_ACCESS`   | Path to the sibling `id-atlas-notes-access` helper executable, when present beside it.      |

These three constructions — the mail child's environment, the run spawner's, and the `id-atlas-notes` launcher's — are the production env-write paths in the tree.

## The `id-config` v1 document

The in-memory `id_config::rollout::Rollout` API stages only revision numbers
strictly above every revision it has committed. Rollback restores the exact
retained record without lowering that high-water mark; failed validation and
aborted staging do not consume revision numbers. This prevents external effects
from being attributed to a different configuration reusing an old number.
This is a library contract, not a deployed CLI rollout executor. See the
[revision identity design record](../../../../doc/2026-12-06T02-30-00Z_design_rollout_revision_identity/2026-12-06T02-30-00Z_design_rollout_revision_identity.md).

The `id-config` crate defines the canonical versioned configuration contract: a `ConfigDocument` in JSON. **The crate has no file location and no loader.** `ConfigDocument::parse(&str)` parses a JSON string in memory, `validate()` checks the hard invariants, and `resolve()` produces a deterministic `ResolvedConfig`, serialised with `canonical_json()`. A deployment that uses this document supplies the string itself; there is no path the crate opens.

The JSON Schema twin lives at `pkgs/id/config/id-config-v1.schema.json` and is kept in lockstep with the Rust types by `pkgs/id/tests/config_invariants.rs`. Companion modules cover layered resolution (`LayerOverride`, `ResolutionInput`, `ResolvedLayers`) and protocol negotiation, whose transcript domain is `id-config/negotiation-transcript/v1`.

The document has **16 top-level keys**: the 10 keys of the base document tabulated below, plus the six slice-03 planes — `fanout`, `peers`, `storage`, `tiers`, `links`, and `namespaces` — covered in [The slice-03 planes](#the-slice-03-planes-storage-tiers-remotes-links-peers-namespaces) after the worked example. Every struct is `deny_unknown_fields`: an unknown key rejects the document. Validation is fail-closed throughout.

| Key                            | Type / values                                                     | Default / rule                                                                                                                                                                                      |
| ------------------------------ | ----------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `schema_version`               | `u32`                                                             | **Required.** Must equal `1`, else the document is rejected with `UnsupportedSchemaVersion`.                                                                                                        |
| `config_id`                    | string                                                            | **Required**, non-empty.                                                                                                                                                                            |
| `revision`                     | `u64`                                                             | **Required.**                                                                                                                                                                                       |
| `mode`                         | `single-node` \| `hosted-tenant` \| `federated-relay`             | **Required.** Seeds the behaviour defaults below.                                                                                                                                                   |
| `protocol_versions`            | string array                                                      | **Required**, non-empty, duplicate-free. The resolved form is sorted.                                                                                                                               |
| `ceilings`                     | object                                                            | **Required.** Every field must be ≥ 1, else `ZeroCeiling`.                                                                                                                                          |
| `ceilings.max_hops`            | `u32`                                                             | Hard cap on relay hops.                                                                                                                                                                             |
| `ceilings.max_bytes`           | `u64`                                                             | Hard cap on a single-operation payload.                                                                                                                                                             |
| `ceilings.max_time_ms`         | `u64`                                                             | Hard cap on single-operation wall-clock time.                                                                                                                                                       |
| `ceilings.max_fan_out`         | `u32`                                                             | Hard cap on delivery targets.                                                                                                                                                                       |
| `gates`                        | object                                                            | Default: all `true`. Setting any gate to `false` **rejects** the document with `FixedGateDisabled`.                                                                                                 |
| `gates.signature_verification` | bool, const `true`                                                | One of the five fixed gate IDs: `signature-verification`, `validation`, `replay-protection`, `authorization`, `tenant-scope`. Gates are mechanism, not behaviour.                                   |
| `gates.validation`             | bool, const `true`                                                | As above.                                                                                                                                                                                           |
| `gates.replay_protection`      | bool, const `true`                                                | As above.                                                                                                                                                                                           |
| `gates.authorization`          | bool, const `true`                                                | As above.                                                                                                                                                                                           |
| `gates.tenant_scope`           | bool, const `true`                                                | As above.                                                                                                                                                                                           |
| `behavior`                     | object                                                            | Default: empty. Every field `None` means "inherit the previous plane".                                                                                                                              |
| `behavior.max_hops`            | `u32`, optional                                                   | Must fit the applicable (possibly narrowed) ceiling.                                                                                                                                                |
| `behavior.sync_scope`          | `metadata` \| `full`, optional                                    | —                                                                                                                                                                                                   |
| `behavior.tier`                | `cold` \| `warm` \| `hot`, optional                               | Tier labels never authorise access.                                                                                                                                                                 |
| `overrides`                    | array of scoped overrides                                         | Default `[]`. Applied in scope-name order. A duplicate scope rejects the document.                                                                                                                  |
| `overrides[].scope`            | string                                                            | Required, non-empty.                                                                                                                                                                                |
| `overrides[].ceilings`         | object: `max_hops?`, `max_bytes?`, `max_time_ms?`, `max_fan_out?` | May only **narrow** a ceiling. Widening is rejected with `CeilingWidened`; it is never clamped.                                                                                                     |
| `overrides[].behavior`         | object                                                            | Same shape and rules as `behavior`.                                                                                                                                                                 |
| `extensions`                   | map of string to JSON                                             | Default `{}`. Keys must be namespaced, matching `^[^./\s]+([./][^./\s]+)+$` (for example `example.com/experiment`). Values are retained verbatim in the resolved output and are **never executed**. |

Field classes: mechanism fields are `schema_version`, `config_id`, `revision`, `protocol_versions`, `ceilings`, `gates`. Behaviour fields are `mode`, `behavior`, `overrides`, `extensions`, and the six slice-03 planes (`fanout`, `peers`, `storage`, `tiers`, `links`, `namespaces`). No plane — document, mode, tenant, peer, link, storage, or operation scope — may disable a fixed gate. The `ResolvedConfig` adds `provenance`: for each behaviour field, one of `mode:<mode>`, `document`, or `override:<scope>`.

### Mode behaviour defaults

| Mode              | `max_hops` | `sync_scope` | `tier` |
| ----------------- | ---------- | ------------ | ------ |
| `single-node`     | `1`        | `metadata`   | `cold` |
| `hosted-tenant`   | `3`        | `full`       | `warm` |
| `federated-relay` | `5`        | `full`       | `hot`  |

### Worked example

A toy document, and what resolution does to it:

```json
{
  "schema_version": 1,
  "config_id": "toy-node",
  "revision": 4,
  "mode": "single-node",
  "protocol_versions": ["v1"],
  "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 8 },
  "behavior": { "tier": "warm" },
  "overrides": [{ "scope": "relay", "ceilings": { "max_hops": 2 } }]
}
```

Resolution: behaviour starts from the `single-node` defaults (`max_hops 1`, `metadata`, `cold`), the document's `behavior.tier` replaces `tier` with `warm` (provenance `document`), and the `relay` override narrows that scope's `max_hops` ceiling to `2`. Changing the override to `"max_hops": 9` would reject the whole document with `CeilingWidened`, because `9` widens the document ceiling of `4`. Adding `"gates": {"validation": false}` would reject it with `FixedGateDisabled`.

### The slice-03 planes: storage, tiers, remotes, links, peers, namespaces

Slice 03 of the #9111 configuration surface (parts 2–7) added six behaviour planes to the document, one module each in the `id-config` crate (`storage.rs`, `tiers.rs`, `remotes.rs`, `links.rs`, `peers.rs`, `namespaces.rs`). Every plane is optional: an absent plane, an absent key, or an explicit `null` means the built-in default stated below, and resolution is deterministic — the resolved form of `fanout.remotes` is sorted by priority and of `peers[].operations` is sorted, so authoring order carries no meaning. A binding that names an adapter or durability the build does not advertise rejects the document at load; it never falls back at runtime.

**`fanout` — query fan-out and its remotes.** The fan-out keys bound how one query spreads across peers. Each key is validated against `1 ..= limit`, where the limit is fixed in the crate; a value above its limit rejects the document at load instead of being clamped.

| Key                          | Default           | Limit (reject above) | Rule                                                                                                                             |
| ---------------------------- | ----------------- | -------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `fanout.deadline_ms`         | `5000`            | `60000`              | Whole fan-out query deadline.                                                                                                    |
| `fanout.per_peer_timeout_ms` | `2000`            | `30000`              | Per-peer timeout. A value above `deadline_ms` is accepted and clamped to it in the resolved config — the one clamp in the plane. |
| `fanout.peer_breadth`        | `4`               | `16`                 | How many peers one query asks at once. The hop bound is `ceilings.max_hops`, itself rejected above `8`.                          |
| `fanout.remotes[]`           | `[]` (local-only) | —                    | The peers fan-out queries may ask; see below. Omitted from the canonical encoding when empty.                                    |

Each `fanout.remotes[]` entry names a peer that fan-out may ask:

| Key          | Rule                                                                                         |
| ------------ | -------------------------------------------------------------------------------------------- |
| `peer_id`    | **Required.** Must have a `peers[]` entry granting `query.out`; at most one remote per peer. |
| `priority`   | **Required.** Ask order, lowest first; ties keep list order. Ordering only.                  |
| `relay`      | Default `false`. `true` needs a `fully_trusted` peer with `relay_granted`.                   |
| `timeout_ms` | Optional as written; always set in the resolved config, to the effective timeout.            |
| `scope`      | Default: the peer's `scope`.                                                                 |

**`peers[]` — the peer plane.** Each entry is one peer relationship:

| Key                         | Default            | Rule                                                                                                                                                                                                                                                                                                     |
| --------------------------- | ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `peer_id`                   | —                  | **Required**, non-empty, unique in the document: the peer's signing identity.                                                                                                                                                                                                                            |
| `class`                     | `unknown`          | Trust class: `fully_trusted` (broad configured operations in both directions; never a validation bypass), `send_only` (we send, never accept peer-originated data), `accept_signed_from` (inbound acceptance only, for objects passing the full gate), `unknown` (no configured trust: deny everything). |
| `operations`                | none               | Operations granted, each at most once: `sync.accept`, `sync.send`, `query.out`, `query.answer`, `relay` (relaying a third party's query is governed only by `relay_granted`).                                                                                                                            |
| `operation_overrides`       | none               | Per-operation overrides keyed by operation name. Only two keys can be chosen per operation: `adapter` (must be one the build advertises) and `timeout_ms` (within `1 ..= 30000`); an absent key or `null` keeps the link-kind default. Omitted from the canonical encoding when empty.                   |
| `relay_granted`             | `false`            | The separate relay grant; only meaningful with `fully_trusted`.                                                                                                                                                                                                                                          |
| `scope`                     | deployment default | The scope the policy applies to; absent means the deployment's default scope, present must be non-empty.                                                                                                                                                                                                 |
| `policy_version`            | —                  | **Required.** Monotonic per-peer policy version.                                                                                                                                                                                                                                                         |
| `valid_from` / `expires_at` | none               | Optional RFC 3339 instants bounding when the policy is in force; `expires_at` must be after `valid_from` when both are set.                                                                                                                                                                              |
| `timeout_ms`                | none               | Per-peer timeout within `1 ..= 30000`; absent means the fan-out `per_peer_timeout_ms` applies.                                                                                                                                                                                                           |
| `priority`                  | none               | Fan-out ask order; absent means list position.                                                                                                                                                                                                                                                           |

**`storage` — the storage plane.** Three bindings, each resolved against the adapters this build advertises. This build advertises `redb` with `fsync` durability for the local store and the event log, and **no object-store adapter** (the design's `fs`, `s3`, and `r2` families have no implementation in this build), so `storage.object_store` can only be absent or `null` until one lands.

| Key                    | Keys of the binding                                                     | Defaults                                   |
| ---------------------- | ----------------------------------------------------------------------- | ------------------------------------------ |
| `storage.local_store`  | `adapter`, `durability`, `sync_participation` (`full` \| `none`)        | `redb`, `fsync`, `full`                    |
| `storage.event_log`    | same                                                                    | `redb`, `fsync`, `none`                    |
| `storage.object_store` | `adapter` (**required** when the binding is present), `retention_class` | no object store; retention class `default` |

**`tiers` — the tier map.** A map from tier identifier (at most 64 characters) to a policy of two optional keys: `placement` (`local` — the local persistent store — or `object_store` — the bound `storage.object_store`; default `local`) and `retention` (`indefinite`, or a whole number of days written `<n>d` with `n` at least 1; default `indefinite`). The resolved map always contains the `default` tier. Lookup never reclassifies an unknown identifier and never answers whether access is allowed: a record carrying an unmapped tier is held in the default tier. Tier labels never authorise access (see also `behavior.tier` above).

**`links` — the link plane.** Defaults for the four link kinds. An adapter the build does not advertise rejects the document; this build advertises only `iroh`.

| Key               | Keys                                                  | Defaults                                                   |
| ----------------- | ----------------------------------------------------- | ---------------------------------------------------------- |
| `links.sync`      | `enabled`, `adapter`, `sync_scope`, `retention_class` | off, `iroh`, the resolved `behavior.sync_scope`, `default` |
| `links.query`     | `enabled`, `timeout_ms` (within `1 ..= 30000`)        | off, the resolved `fanout.per_peer_timeout_ms`             |
| `links.send_only` | `enabled`, `adapter`, `retention_class`               | off, `iroh`, `default`                                     |
| `links.control`   | no keys — accepted only as `{}` or `null`             | always on                                                  |

**`namespaces` — the namespace registry reference.** One optional key, `registry` (default `builtin`), naming which local registry names resolve in: `builtin` for the built-in registry, or `server:<id>` / `handle:<id>`, where the id is non-empty, at most 255 characters, and ASCII-graphic only. Any other form rejects the document.

## On-disk configuration: the server-config TOML

`id serve --server-config <FILE>` loads an operator server-config file (`ServerConfig::load`, in `crates/id-cli/src/server_config/`). Every table is optional; an empty file is valid. A malformed file fails startup, naming the parse error. Loading the file needs `world-state` (legacy Cargo alias `world`); see [serve and publications](cli-serve.md).

The file accepts the keys below. `[budgets]` has nine scalar keys plus optional counterparty override rows.

| Key                                            | Default / rule                                                                                                 |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `[create] users[]`                             | With `[create]` absent, anyone may create a group.                                                             |
| `[create] groups[]`                            | As above.                                                                                                      |
| `[create] min_role`                            | Unset means any member may create.                                                                             |
| `[[users]] key`                                | A provisioned user entry.                                                                                      |
| `[[users]] id`                                 | The user's 64-hex Ed25519 public key.                                                                          |
| `[[users]] alias`                              | Optional. Users are provisioned at startup, idempotently.                                                      |
| `[[groups]] key`                               | A provisioned group entry.                                                                                     |
| `[[groups]] name`                              | The group name.                                                                                                |
| `[[groups]] creator`                           | A user key; that user becomes Admin.                                                                           |
| `[[groups]] alias`                             | Optional.                                                                                                      |
| `[[groups.members]] user`                      | A member entry for the group above it.                                                                         |
| `[[groups.members]] role`                      | One of `pull`, `read`, `write`, `manage`, `admin`.                                                             |
| `[policy] freshness_window_seconds`            | `300` (5 minutes).                                                                                             |
| `[policy] pull_policy`                         | `open`. The other value is `members`.                                                                          |
| `[budgets] app_inbound_bytes_per_hour`         | 20 GiB/h: `21474836480`.                                                                                       |
| `[budgets] app_inbound_bytes_per_second`       | 32 MiB/s: `33554432` (the 1-second window of `BudgetPolicy::default` in `id-core`).                            |
| `[budgets] app_outbound_bytes_per_hour`        | 40 GiB/h: `42949672960`.                                                                                       |
| `[budgets] app_outbound_bytes_per_second`      | 64 MiB/s: `67108864`.                                                                                          |
| `[budgets] per_peer_bytes_per_hour`            | 100 MiB/h: `104857600`.                                                                                        |
| `[budgets] per_peer_burst_bytes_per_minute`    | 8 MiB/min: `8388608` (the 60-second window of `BudgetPolicy::default` in `id-core`).                           |
| `[budgets] per_world_bytes_per_hour`           | 100 MiB/h shared by all peers served for each world: `104857600`.                                              |
| `[budgets] per_world_burst_bytes_per_minute`   | 8 MiB/min shared by all peers served for each world: `8388608`.                                                |
| `[budgets] per_ip_bytes_per_hour`              | 250 MiB/h: `262144000`.                                                                                        |
| `[storage] fetched_blob_cache_bytes`           | Unset disables automatic cache GC; a finite cap opts `id serve` into LRU retention for untagged fetched blobs. |
| `[[budgets.counterparty]] peer`                | A per-peer override entry.                                                                                     |
| `[[budgets.counterparty]] bytes_per_window`    | Replaces — does not stack with — the per-peer limits for that peer.                                            |
| `[[budgets.counterparty]] window_seconds`      | The override window.                                                                                           |
| `[[budgets.counterparty]] messages_per_window` | Optional.                                                                                                      |
| `[residency]`, `[[boundaries]]`                | Optional tables; their shapes are owned by `server_config/boundaries.rs`.                                      |

The operator block list is explicitly **not** configuration: it lives in the event store's `blocks` table (see [Data stores and schemas](data-stores.md)), not in this file.

### Budget keys

The parser accepts the nine scalar budget keys listed above. The two per-world range-serving windows are shared across peers in each world. Counterparty override rows replace the per-peer windows for one endpoint.

### Fetched blob retention

`[storage] fetched_blob_cache_bytes` is opt-in: absent means no automatic garbage collection. With a finite cap, `id serve` periodically runs Iroh's mark/sweep GC and retains the most-recently-served untagged fetched blobs within the cap. Tagged blobs are outside this cache cap and remain Iroh GC roots. The current blob-gate reference index is also protected conservatively: any world-referenced blob is retained, even if this means the configured cache cap is exceeded. Because runtime holder discovery is not wired into `serve`, this protects more than only known public-world copies. If the reference snapshot is unavailable, the GC pass aborts rather than treating the world as empty. Serve status and warnings state that tagged/world-referenced bytes are outside the cap and report retained-over-cap references.

### Worked example

A toy server-config file:

```toml
[create]
min_role = "write"

[[users]]
key = "alice"
id = "0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd"
alias = "Ada (toy)"

[[groups]]
key = "toy-club"
name = "Toy Club"
creator = "alice"

[[groups.members]]
user = "alice"
role = "admin"

[policy]
freshness_window_seconds = 300
pull_policy = "members"

[budgets]
per_peer_bytes_per_hour = 104857600
```

At startup, user `alice` and group `toy-club` are provisioned idempotently, group creation requires role `write` or above, pulls are restricted to members, and each peer is budgeted at 100 MiB per hour.

## Embedded `defaults.json`

`crates/id-core/src/defaults.json` is embedded at compile time with `include_str!`. Its shipped content is:

```json
{ "mode": "append", "topic": "id-peer-discovery-v1", "topic_secret": "id-public-discovery-v1" }
```

The schema is the `Defaults` struct in `crates/id-core/src/discovery.rs`, deserialised with `deny_unknown_fields`, so an unknown key fails the parse. Verified against the checkout, it has 7 keys — the survey's count of 6 is one short; the code is the side documented here:

| Key            | Type / default                          | Meaning                                                                                                                                                                |
| -------------- | --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bootstrap`    | string array, default `[]`              | Bootstrap node IDs.                                                                                                                                                    |
| `topic`        | string, optional                        | The gossip discovery topic. Must be supplied together with `topic_secret`.                                                                                             |
| `topic_secret` | string, optional                        | The gossip discovery topic secret. Must be supplied together with `topic`.                                                                                             |
| `web_bindings` | string array, default `[]`              | Web listener bindings, replaced wholesale by `--web-listen`.                                                                                                           |
| `relay`        | relay policy selector, default `N0`     | The relay policy used for connections.                                                                                                                                 |
| `gossip`       | bool, default `true`                    | Whether gossip discovery is enabled by default.                                                                                                                        |
| `mode`         | `append` or `replace`, default `append` | How these defaults combine with the hardcoded constants: `append` keeps the built-in list defaults and appends the file values; `replace` uses the file lists instead. |

Precedence, lowest to highest: hardcoded constants, then `defaults.json`, then CLI flags, then the runtime skip flags `--no-default-bootstrap` and `--no-default-topic`, which discard the file's bootstrap IDs or topic values and fall back to the constants. The `id --version` long form prints which defaults source is in force, as a provenance line naming the file's SHA-256 and mode.

## `[interfaces.web]`: per-app web binding

Each app's `app.toml` may carry an `[interfaces.web]` table, read by `web_interface_from_app_toml` in `crates/id-web/src/app_interface.rs`. It has 3 keys:

| Key      | Default                                 | Rule                                                                                                                             |
| -------- | --------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `mode`   | —                                       | `adapter`: host surfaces render the app. `direct`: the app ships its own frontend; accepted by the parser but not adapter-bound. |
| `route`  | `/world` (for the default world app)    | Must start with `/`, be a valid axum pattern, differ from `socket`, and not collide with the host-reserved route list.           |
| `socket` | `/ws/world` (for the default world app) | Same rules as `route`.                                                                                                           |

The host-reserved route list is mirrored against the main router and the world bridge routes in [The web UI: pages and HTTP API](web-ui.md), so an app cannot claim a host path.

## Data directory layout (paths, not a config file)

The data directory is the current directory by default. `--data-dir <path>` selects one; `--new [NAME]` creates `.iroh/<NAME>/` under the current directory and uses it. All data paths are relative to it: `.iroh-store/`, `.iroh-key`, `.iroh-serve.lock`, `.iroh-meta/`, `.id-worlds/<NAME>/`. `--ephemeral` uses in-memory stores instead. The formats at those paths are specified in [Data stores and schemas](data-stores.md).

Other on-disk configuration locations:

| File              | Location                                                                                                                                                      |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| App manifests     | `app.toml` per app, under `ID_APPS_DIR` or the built-in apps root.                                                                                            |
| Gallery directory | `--gallery-dir` / `ID_GALLERY_DIR`: verified `<content-hash>.idpb` bundle files plus an `operator/` folder holding collections, tags and admission decisions. |
| Directory journal | `directory.jsonl` in the server-config directory.                                                                                                             |
| Keysets           | `.id-keyset.jsonl` and `.id-keyset-client.jsonl`.                                                                                                             |

## Serve, web and world defaults that act as configuration

These CLI defaults are configuration in effect; the flags themselves are specified in [serve and publications](cli-serve.md) and [World commands: administering and verifying](cli-worlds-admin.md).

| Setting                                  | Literal default                   |
| ---------------------------------------- | --------------------------------- |
| `--web`                                  | off                               |
| `--port`                                 | `3000`                            |
| `--bind`                                 | `127.0.0.1`                       |
| `--web-token`                            | unset (no gate)                   |
| `--web-cookie-secure`                    | `false`                           |
| `--world-name`                           | `lobby`                           |
| `--world-checkpoint-every`               | `1000`; `0` means never trim      |
| `--world-max-open`                       | `256`                             |
| `--world-max-sessions`                   | `1024`                            |
| `--world-idle-secs`                      | `600` (`900` with `--world-host`) |
| `--world-host`                           | `false`                           |
| `--world-boot-window-secs`               | `600`                             |
| `--world-cap-policy`                     | `deny`                            |
| Gossip topic (hardcoded fallback)        | `id-peer-discovery-v1`            |
| Gossip topic secret (hardcoded fallback) | `id-public-discovery-v1`          |
