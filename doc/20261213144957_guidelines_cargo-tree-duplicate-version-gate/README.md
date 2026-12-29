# Guidelines — cargo tree duplicate-version gate in workspace CI (#25036)

Created: 2026-12-13 · Lane 0822-N (delta PRESS) · Issue: developing-today/code#25036
Source supplement: `doc/20261213124702_research_supplement-cargo-tree-duplicates-invert-edges-features-graph/README.md`

## Purpose

Catch two accidents early, in CI, before they harden into the dependency graph:

1. **Accidental multi-major duplication** — the same crate resolved at two or
   more major versions in one workspace, when one would do (bloat, split
   type identity, doubled compile time).
2. **Unintended dev-dependency feature unification** — a dev-dependency
   enabling features that then unify into normal/build edges for production
   artifacts.

## The gate

Run per Cargo workspace (repo root, `pkgs/id`, and the standalone
`pkgs/id/benchmarks` workspace), in the workspace's existing CI job or a
scheduled job on main:

```sh
# 1. Duplicates across all edges (informational inventory)
cargo tree -d --locked

# 2. The gate view: normal + build edges only (dev edges excluded, so
#    dev-only feature unification cannot trip the gate)
cargo tree -d -e normal,build --locked

# 3. Why is a crate duplicated? (per crate, on demand)
cargo tree -i <crate>@<version> -e normal,build
```

## Failure policy — baseline ratchet, not fail-on-any

A hard fail on any duplicate is not viable today: the measured baseline
(below) is 114 duplicated crate names in `pkgs/id` alone, most of them
legitimate transitional or platform duplicates (the `windows-*` /
`objc2-*` families, `syn 1/2/3`, `rand 0.8/0.9/0.10` during migrations).
The gate therefore works as a **ratchet against a committed baseline**:

- The baseline is the duplicate inventory produced by command (2),
  committed next to the workflow and regenerated only by a PR that says
  so in its description.
- CI fails when the gate view gains a **new duplicated crate name**, or a
  **new version** of an already-duplicated name, relative to the baseline.
- CI never fails for a duplicate that disappears — the baseline is
  regenerated (ratcheted down) in the same PR that removes it.
- **Cross-major duplicates are the priority signal**: 17 of the
  114 baseline names in `pkgs/id` span more than one major version.
  A new cross-major duplicate needs an explicit justification line in
  the baseline PR; a same-major duplicate (patch/minor split) is noted
  but may be ratcheted without discussion.
- Duplicates with 3+ resolved versions (12 in the baseline:
  `getrandom`, `glam`, `hashbrown`, `phf`, `phf_shared`, `rand`, `rand_chacha`, `rand_core`, `redb`, `redox_syscall`, `syn`, `windows-sys`) are called out in the
  baseline file header as first candidates for unification work.

## Feature-unification check

Command (2)'s `-e normal,build` exclusion is the mechanism: if a crate or
feature appears in `cargo tree -d` (all edges) but not in the gate view,
the duplication is dev-only and does not ship. To see which features a
dev-dependency is unifying into a production crate, diff:

```sh
cargo tree -e normal,build -f "{p} {f}" | sort -u   # shipped features
cargo tree -e normal,build,dev -f "{p} {f}" | sort -u
```

A feature present only in the second listing is dev-unified; if it later
appears in the first, that is a gate event and the baseline PR must name
the dependency that enabled it.

## Measured baseline — pkgs/id, main @ 668e3980c117ff28a80d342b8224bd4f96724e88

Computed firsthand by lane 0822-N, 2026-12-13, from the committed
`pkgs/id/Cargo.lock` (blob `1f43fb9b2f3f6d0da389a60584cbe22be2423bf4`,
318,090 B) — the same resolved set `cargo tree -d` reports:
**1166 packages, 1038 unique crate names, 114
duplicated names, 17 of them cross-major.**

| Crate                     | Resolved versions                                |
| ------------------------- | ------------------------------------------------ |
| `accesskit_consumer`      | 0.35.0, 0.38.0                                   |
| `aead`                    | 0.5.2, 0.6.1                                     |
| `aes`                     | 0.8.4, 0.9.3                                     |
| `aes-gcm`                 | 0.10.3, 0.11.1                                   |
| `argon2`                  | 0.5.3, 0.6.0                                     |
| `base16ct`                | 0.2.0, 1.0.0                                     |
| `base64`                  | 0.22.1, 0.23.1                                   |
| `bit-set`                 | 0.11.1, 0.9.1                                    |
| `bit-vec`                 | 0.10.1, 0.9.1                                    |
| `bitflags`                | 1.3.2, 2.13.2                                    |
| `blake2`                  | 0.10.6, 0.11.0                                   |
| `block-buffer`            | 0.10.4, 0.12.1                                   |
| `block2`                  | 0.5.1, 0.6.2                                     |
| `chacha20`                | 0.10.2, 0.9.1                                    |
| `chacha20poly1305`        | 0.10.1, 0.11.0                                   |
| `cipher`                  | 0.4.4, 0.5.2                                     |
| `codespan-reporting`      | 0.12.0, 0.13.1                                   |
| `const-oid`               | 0.10.2, 0.9.6                                    |
| `constant_time_eq`        | 0.4.2, 0.6.2                                     |
| `core-foundation`         | 0.10.1, 0.9.4                                    |
| `cpufeatures`             | 0.2.17, 0.3.1                                    |
| `crypto-bigint`           | 0.5.5, 0.7.11                                    |
| `crypto-common`           | 0.1.7, 0.2.2                                     |
| `ctr`                     | 0.10.1, 0.9.2                                    |
| `curve25519-dalek`        | 4.1.3, 5.1.0                                     |
| `der`                     | 0.7.10, 0.8.2                                    |
| `digest`                  | 0.10.7, 0.11.3                                   |
| `downcast-rs`             | 1.2.1, 2.0.2                                     |
| `ed25519`                 | 2.2.3, 3.0.0                                     |
| `ed25519-dalek`           | 2.2.0, 3.0.0                                     |
| `elliptic-curve`          | 0.13.8, 0.14.1                                   |
| `embedded-io`             | 0.4.0, 0.6.1                                     |
| `fallible-iterator`       | 0.2.0, 0.3.0                                     |
| `ff`                      | 0.13.1, 0.14.0                                   |
| `fiat-crypto`             | 0.2.9, 0.3.0                                     |
| `foldhash`                | 0.1.5, 0.2.0                                     |
| `font-types`              | 0.11.3, 0.12.7                                   |
| `getrandom`               | 0.2.17, 0.3.4, 0.4.4                             |
| `ghash`                   | 0.5.1, 0.6.0                                     |
| `glam`                    | 0.30.10, 0.31.1, 0.32.1, 0.33.12                 |
| `group`                   | 0.13.0, 0.14.0                                   |
| `hash32`                  | 0.2.1, 0.3.1                                     |
| `hashbrown`               | 0.14.5, 0.15.5, 0.16.1, 0.17.1                   |
| `heapless`                | 0.7.17, 0.9.3                                    |
| `hkdf`                    | 0.12.4, 0.13.0                                   |
| `hmac`                    | 0.12.1, 0.13.0                                   |
| `inout`                   | 0.1.4, 0.2.2                                     |
| `itertools`               | 0.13.0, 0.14.0                                   |
| `jni`                     | 0.21.1, 0.22.4                                   |
| `jni-sys`                 | 0.3.1, 0.4.1                                     |
| `k256`                    | 0.13.4, 0.14.0                                   |
| `linux-raw-sys`           | 0.12.1, 0.4.15                                   |
| `lru`                     | 0.18.5, 0.19.0                                   |
| `miniz_oxide`             | 0.8.9, 0.9.1                                     |
| `n0-mainline`             | 0.7.2, 0.8.0                                     |
| `nom`                     | 7.1.3, 8.0.0                                     |
| `num-bigint`              | 0.4.8, 0.5.1                                     |
| `objc2`                   | 0.5.3, 0.6.5                                     |
| `objc2-app-kit`           | 0.2.2, 0.3.2                                     |
| `objc2-foundation`        | 0.2.2, 0.3.2                                     |
| `objc2-metal`             | 0.2.2, 0.3.2                                     |
| `objc2-quartz-core`       | 0.2.2, 0.3.2                                     |
| `p256`                    | 0.13.2, 0.14.0                                   |
| `p384`                    | 0.13.1, 0.14.0                                   |
| `password-hash`           | 0.5.0, 0.6.1                                     |
| `phf`                     | 0.12.1, 0.13.1, 0.14.0                           |
| `phf_shared`              | 0.12.1, 0.13.1, 0.14.0                           |
| `pkcs8`                   | 0.10.2, 0.11.0                                   |
| `poly1305`                | 0.8.0, 0.9.1                                     |
| `polyval`                 | 0.6.2, 0.7.3                                     |
| `primeorder`              | 0.13.6, 0.14.0                                   |
| `quick-xml`               | 0.41.0, 0.42.0                                   |
| `r-efi`                   | 5.3.0, 7.2.0                                     |
| `rand`                    | 0.10.4, 0.8.8, 0.9.5                             |
| `rand_chacha`             | 0.10.0, 0.3.1, 0.9.0                             |
| `rand_core`               | 0.10.1, 0.6.4, 0.9.5                             |
| `read-fonts`              | 0.39.2, 0.41.0                                   |
| `redb`                    | 3.1.3, 4.6.0, 5.0.1                              |
| `redox_syscall`           | 0.4.1, 0.5.18, 0.9.5                             |
| `rustc-hash`              | 1.1.0, 2.1.3                                     |
| `rustix`                  | 0.38.44, 1.1.5                                   |
| `salsa20`                 | 0.10.2, 0.11.0                                   |
| `sec1`                    | 0.7.3, 0.8.1                                     |
| `sha1`                    | 0.10.7, 0.11.0                                   |
| `sha2`                    | 0.10.9, 0.11.3                                   |
| `sha3`                    | 0.11.0, 0.12.0                                   |
| `shlex`                   | 1.3.0, 2.0.1                                     |
| `signature`               | 2.2.0, 3.0.0                                     |
| `simple-dns`              | 0.12.0, 0.13.1                                   |
| `skrifa`                  | 0.42.1, 0.44.0                                   |
| `smol_str`                | 0.1.24, 0.2.2                                    |
| `spin`                    | 0.10.1, 0.9.9                                    |
| `spki`                    | 0.7.3, 0.8.1                                     |
| `syn`                     | 1.0.109, 2.0.119, 3.0.10                         |
| `synstructure`            | 0.13.2, 0.14.0                                   |
| `thiserror`               | 1.0.69, 2.0.21                                   |
| `thiserror-impl`          | 1.0.69, 2.0.21                                   |
| `tokio-tungstenite`       | 0.29.0, 0.30.0                                   |
| `tower-http`              | 0.6.11, 0.7.1                                    |
| `tungstenite`             | 0.29.0, 0.30.0                                   |
| `universal-hash`          | 0.5.1, 0.6.1                                     |
| `wasi`                    | 0.11.1+wasi-snapshot-preview1, 0.14.7+wasi-0.2.4 |
| `wasm-encoder`            | 0.258.3, 0.264.0                                 |
| `wasmparser`              | 0.258.3, 0.264.0                                 |
| `windows-sys`             | 0.45.0, 0.52.0, 0.61.2                           |
| `windows-targets`         | 0.42.2, 0.52.6                                   |
| `windows_aarch64_gnullvm` | 0.42.2, 0.52.6                                   |
| `windows_aarch64_msvc`    | 0.42.2, 0.52.6                                   |
| `windows_i686_gnu`        | 0.42.2, 0.52.6                                   |
| `windows_i686_msvc`       | 0.42.2, 0.52.6                                   |
| `windows_x86_64_gnu`      | 0.42.2, 0.52.6                                   |
| `windows_x86_64_gnullvm`  | 0.42.2, 0.52.6                                   |
| `windows_x86_64_msvc`     | 0.42.2, 0.52.6                                   |
| `x25519-dalek`            | 2.0.1, 3.0.0                                     |

## Operating notes

- Regenerate the baseline with the exact commands above on a clean
  checkout of the PR branch; never hand-edit it.
- The gate reads lockfiles only — it adds no build time beyond
  `cargo tree` resolution (seconds) and needs no network with `--locked`.
- Workspaces without a committed lockfile cannot be gated; commit the
  lockfile first (see #24859 for the `pkgs/id/benchmarks` case).
- Removing a duplicate is ordinary dependency work (upgrade the lagging
  consumer); the gate's job is only to stop silent accumulation.
