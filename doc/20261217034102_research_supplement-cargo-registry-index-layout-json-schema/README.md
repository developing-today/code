# Research Supplement: Cargo Registry Index Layout and JSON-Lines Schema

- **Batch**: `21513-b281` (`Track I`, cells `I370`-`I372`)
- **Primary Source**: The Cargo Book -- Registry Index (`https://doc.rust-lang.org/cargo/reference/registry-index.html`)
- **Scope**: Additive, docs-only Cargo packaging reference covering registry index directory sharding, root `config.json`, and per-package JSON-lines version records (`cksum`, `yanked`, `features2`, `v`).

## 1. Directory Sharding Layout (Index Files)

To avoid placing tens of thousands of crate files in a single directory, Cargo's registry index (for both `git` and `sparse+` HTTP protocols) shards package metadata files by lowercase package name length:

| Package Name Length | Relative Index Path                | Example       |
| :------------------ | :--------------------------------- | :------------ |
| 1 character         | `1/<name>`                         | `1/a`         |
| 2 characters        | `2/<name>`                         | `2/ab`        |
| 3 characters        | `3/<first-char>/<name>`            | `3/f/foo`     |
| 4+ characters       | `<chars 0..2>/<chars 2..4>/<name>` | `se/rd/serde` |

At the root of the index sits `config.json`, which advertises the crate download URL template (`dl`), optional publish Web API endpoint (`api`), and whether client authentication is required (`auth-required`).

## 2. Per-Version JSON-Lines Record Schema

Each package index file contains one JSON object per line (NDJSON), one line per published version of that crate. Key metadata fields beyond the manifest itself include:

- **`cksum`**: SHA-256 hex digest of the `.crate` tarball, verified by Cargo on download and persisted in `Cargo.lock` to detect tampering or corruption.
- **`yanked`**: Boolean indicating whether the version has been yanked from new dependency resolution while remaining fetchable for existing `Cargo.lock` files.
- **`features2`**: Extended feature map supporting newer feature syntax such as `dep:<name>` (non-implicit optional dependency features) and weak dependency features (`chrono?/serde`) without breaking older Cargo versions that only read `features`.
- **`v`**: Schema version integer (e.g., `2` when `features2` is populated) allowing Cargo resolvers to distinguish legacy vs. extended feature records cleanly.

## 3. Sparse vs. Git Index Operational Implications

Because both protocols share the exact same sharded path layout and JSON-lines schema, migrating an internal registry from `git` to `sparse+https://` only requires serving the static index tree over HTTP with standard caching headers (`ETag` / `If-None-Match` or `Last-Modified`), letting Cargo fetch individual crate files on demand instead of cloning the full Git history.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It documents upstream Cargo Registry Index structure for package-registry and dependency-tooling reference without modifying repository code or claiming compiled verification.

| Package Name Length | Relative Index Path                | Example       |
| :------------------ | :--------------------------------- | :------------ |
| 1 character         | `1/<name>`                         | `1/a`         |
| 2 characters        | `2/<name>`                         | `2/ab`        |
| 3 characters        | `3/<first-char>/<name>`            | `3/f/foo`     |
| 4+ characters       | `<chars 0..2>/<chars 2..4>/<name>` | `se/rd/serde` |
