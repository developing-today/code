# Research Supplement: Cargo Alternate Registries and Index Protocols

- **Batch**: `21513-b279` (`Track I`, cells `I367`-`I369`)
- **Primary Source**: The Cargo Book -- Registries (`https://doc.rust-lang.org/cargo/reference/registries.html`)
- **Scope**: Additive, docs-only reference covering alternate registry configuration, `git` vs. `sparse+` index protocols, `package.publish` allow-lists, and registry publishing isolation rules.

## 1. Registry Architecture and Configuration

By default, Cargo resolves and publishes crates against `crates.io`. Organizations hosting private or internal crates configure named alternate registries in `.cargo/config.toml` or via environment variables:

```toml
[registries.my-registry]
index = "sparse+https://my-intranet:8080/index/"

[registry]
default = "my-registry"
```

Equivalent configuration can be supplied without editing config files by exporting `CARGO_REGISTRIES_<NAME>_INDEX` (for example, `CARGO_REGISTRIES_MY_REGISTRY_INDEX`).

## 2. Git vs. Sparse Index Protocols

Cargo supports two remote index protocols, selected by the URL prefix of `registries.<name>.index`:

| Protocol | Index URL Prefix          | Transport Behavior                                                        | Trade-off                                                                  |
| :------- | :------------------------ | :------------------------------------------------------------------------ | :------------------------------------------------------------------------- |
| `sparse` | `sparse+https://...`      | Fetches individual crate metadata files over plain HTTP on demand.        | Avoids full-index cloning; cuts network bandwidth and resolution latency.  |
| `git`    | Any URL without `sparse+` | Clones and fetches a Git repository containing the entire registry index. | Works with plain Git hosting but incurs full-history/index clone overhead. |

For `crates.io` itself, Cargo selects between the two protocols via `registries.crates-io.protocol`.

## 3. Publishing Controls and Cross-Registry Guardrails

- **Explicit target selection**: Commands such as `cargo publish` and `cargo login` accept `--registry=<name>` to target a configured alternate registry (or rely on `[registry] default`).
- **API token input paths**: Authentication tokens for publishing can be stored via `cargo login --registry=<name>` in `$HOME/.cargo/`, passed directly with `--token`, or injected via `CARGO_REGISTRIES_<NAME>_TOKEN`.
- **Accidental publish prevention (`package.publish`)**: Setting `publish = ["my-registry"]` in `Cargo.toml` restricts publishing strictly to the listed registry names, preventing closed-source crates from being pushed to `crates.io`. Setting `publish = false` (equivalent to `publish = []`) blocks all publishing.
- **`crates.io` dependency restriction**: `crates.io` rejects packages that declare dependencies hosted on alternate registries; crates published to `crates.io` must depend exclusively on crates available on `crates.io`.

## 4. Mirroring vs. Alternate Registries

Alternate registries represent distinct crate namespaces with independent indices and web APIs. When the goal is mirroring or offline vendoring of an existing registry (such as `crates.io`) without changing dependency registry names, Cargo provides Source Replacement rather than alternate registry declarations.

## 5. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes upstream Cargo registry rules for build and workspace tooling design without altering repository code or claiming compiled verification.

| Protocol | Index URL Prefix          | Transport Behavior                                                        | Trade-off                                                                  |
| :------- | :------------------------ | :------------------------------------------------------------------------ | :------------------------------------------------------------------------- |
| `sparse` | `sparse+https://...`      | Fetches individual crate metadata files over plain HTTP on demand.        | Avoids full-index cloning; cuts network bandwidth and resolution latency.  |
| `git`    | Any URL without `sparse+` | Clones and fetches a Git repository containing the entire registry index. | Works with plain Git hosting but incurs full-history/index clone overhead. |
