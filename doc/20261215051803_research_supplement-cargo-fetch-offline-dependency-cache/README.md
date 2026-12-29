# Cargo `cargo fetch` Offline Dependency Cache Preparation

- **Track / Cells**: Track I (`I250`, `I251`, `I252`)
- **Batch**: `21513-b191` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Command Behavior and Lockfile Interaction

`cargo fetch` downloads all registry (`crates.io` or alternate registries) and Git dependencies required by a package or workspace into the local Cargo cache (`$CARGO_HOME`) without compiling any targets.

- **With an existing `Cargo.lock`**: Ensures every locked crate and Git revision is downloaded locally so subsequent commands (`cargo build`, `cargo test`, `cargo clippy`) can run with `--offline` or `--frozen` as long as `Cargo.lock` remains unchanged.
- **Without `Cargo.lock`**: Generates `Cargo.lock` first via dependency resolution, then downloads the resolved graph.
- **Target scoping (`--target`)**: When `--target` is omitted, Cargo fetches dependencies for **all** target triples declared in conditional `[target.'cfg(...)'.dependencies]` sections. Passing one or more `--target <triple>` flags restricts downloads to the specified target(s), reducing cache footprint in container image builds.

## 2. Reproducibility Flags: `--locked`, `--offline`, and `--frozen`

| Flag        | Lockfile Check                                        | Network Access | Typical Use                                                                                              |
| ----------- | ----------------------------------------------------- | -------------- | -------------------------------------------------------------------------------------------------------- |
| `--locked`  | Fails if `Cargo.lock` is missing or would be modified | Allowed        | CI pre-fetch stage (`cargo fetch --locked`)                                                              |
| `--offline` | Allowed to resolve using only locally cached crates   | Prohibited     | Disconnected local builds; note that resolution may pick older cached versions if `Cargo.lock` is absent |
| `--frozen`  | Equivalent to `--locked --offline`                    | Prohibited     | Hermetic build stages after `cargo fetch --locked`                                                       |

- Equivalent configuration can be set via `net.offline = true` in `.cargo/config.toml` or `CARGO_NET_OFFLINE=true`.

## 3. `cargo fetch` vs. `cargo vendor` in Build Pipelines

- **Container layer caching (`cargo fetch --locked`)**: Ideal for multi-stage Docker or CI runner caches where `$CARGO_HOME` is persisted across builds and the repository does not need to commit third-party source trees.
- **Air-gapped / source-tarball distribution (`cargo vendor`)**: Required when builds must ship self-contained third-party sources inside the artifact tree and rewrite registry lookups via `[source.crates-io] replace-with = "vendored-sources"`.
- **Cache hygiene**: Because `cargo fetch` populates `$CARGO_HOME/registry/cache` and `$CARGO_HOME/git/db`, CI images that copy only `Cargo.toml` and `Cargo.lock` into an early layer can cache dependency downloads independently of application source edits.

## 4. Primary Sources

- The Cargo Book (`cargo fetch` Reference): https://doc.rust-lang.org/cargo/commands/cargo-fetch.html
- Cargo Offline FAQ Tracking Issue (`--frozen` vs `--offline`): https://github.com/rust-lang/cargo/issues/14330
  | Flag | Lockfile Check | Network Access | Typical Use |
  | --- | --- | --- | --- |
  | `--locked` | Fails if `Cargo.lock` is missing or would be modified | Allowed | CI pre-fetch stage (`cargo fetch --locked`) |
  | `--offline` | Allowed to resolve using only locally cached crates | Prohibited | Disconnected local builds; note that resolution may pick older cached versions if `Cargo.lock` is absent |
  | `--frozen` | Equivalent to `--locked --offline` | Prohibited | Hermetic build stages after `cargo fetch --locked` |
