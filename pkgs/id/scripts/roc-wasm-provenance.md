# Opt-in Roc Wasm compiler receipt

Run this on a Fleet runner after preparing the app's platform host.
This does not change released app build scripts or install behavior.

From `pkgs/id`, with the pinned Roc executable on PATH:

```sh
work=$(mktemp -d)
bash examples/roc-world/build-host.sh &&
  python3 -B scripts/roc_wasm_provenance.py build     apps/asteroids/program/main.roc "$work/bundle" --wasm-memory 8454144 &&
  python3 -B scripts/roc_wasm_provenance.py check "$work/bundle"
```

## CLI and validation contract

`scripts/roc_wasm_provenance.py` parses arguments strictly with
`allow_abbrev=False` (#3352): unaccounted or malformed options exit with status
`2` before resolving tools or touching files. Runtime, compiler, or receipt
verification failures exit with status `1`, and successful `build`/`check` runs
exit with status `0`.

- `--roc <name|path>` (optional, must precede the `build` or `check`
  subcommand) — overrides the `ROC` environment variable (default `roc`). Must
  be non-empty, free of NUL bytes, and resolve to a regular file.
- `build <entry> <bundle> [--wasm-memory <bytes>]` — compiles a regular `.roc`
  `entry` file for `wasm32` into a new `bundle` directory created exclusively
  with mode `0o700` (removed on failure so partial bundles are never left
  behind). `--wasm-memory`, when supplied, must be a positive decimal integer
  without leading zeros in `1..4294967296` bytes (4 GiB).
- `check <bundle> [--source <entry>] [--json]` — validates `provenance.json`
  (schema `2` or legacy schema `1`) and `module.wasm` against the active
  compiler pin in `pkgs/id/nix/roc-version` and the resolved Roc entrypoint.
  Passing `--source <entry>` also verifies the receipt's recorded `"source"`
  entry basename (a regular `.roc` file) and SHA-256 against `<entry>`, failing
  closed on schema `1` receipts because they do not record a source entry.

For automation, `check <bundle> [--source <entry>] --json` writes the validated
receipt (schema `2`, or legacy schema `1`) as one JSON line only after every
check passes. A failure still returns status `1` and reports its reason on
stderr with no stdout. Without `--json`, the success message remains
human-readable. JSON output is not an attestation.

The expected compiler version pin is read from `pkgs/id/nix/roc-version`.
Version checks enforce a 15-second timeout and `roc build` enforces a
240-second timeout; the compiler binary's SHA-256 is re-checked after both
`roc version` and `roc build`, and the `.roc` source entry's SHA-256 is
re-checked after `roc build`, to reject mid-run replacement or edits.

## Receipt schema and guarantees

`bundle` must not exist when the build begins. The output directory contains
`module.wasm` (verified to be a regular, non-symlink file starting with the
core WebAssembly v1 magic/version header `\x00asm\x01\x00\x00\x00`) and a
structured `provenance.json` (regular, non-symlink file capped at 4,096 bytes)
with exact schema `2` (#26108):

```json
{
  "schema": 2,
  "compiler": {
    "version": "<pkgs/id/nix/roc-version>",
    "entrypoint_sha256": "<64 lowercase hex chars>"
  },
  "source": {
    "name": "<entry>.roc",
    "sha256": "<64 lowercase hex chars>"
  },
  "artifact": {
    "name": "module.wasm",
    "sha256": "<64 lowercase hex chars>"
  }
}
```

Legacy schema `1` receipts (which omit the `"source"` object) remain accepted
by `check <bundle>` unless `--source <entry>` is passed.

If the resolved command is a launcher (including the repository's Nix wrapper),
its `entrypoint_sha256` covers the launcher, not anything it executes. To bind
the underlying compiler bytes, pass that binary directly via `--roc` for
**both** operations. For this repository's current Nix pin, it is
`.roc-wrapped` beside the resolved `roc` entrypoint; give the actual binary the
same build environment and tools needed by the wrapper.

The checker rejects duplicate or unknown receipt fields, oversized receipts
(`> 4096` bytes), a mismatched `pkgs/id/nix/roc-version` pin, and an unexpected
artifact label before asking the compiler for its version. It does not execute
or validate the Wasm beyond checking its header and digest. Use a private parent
directory you control for the output bundle.

## Host ABI & Platform Contracts

- **Target Wasm32 platforms:** `scripts/roc_wasm_provenance.py build` compiles
  `.roc` entrypoints with `--target=wasm32` for guests targeting
  [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc) (16
  `plaza_*` exports + linear `memory`, 8 callbacks, including
  `plaza_abi_version`, `plaza_compiler_dialect_version`, and
  `plaza_state_codec_version`; see
  [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md)),
  [`examples/roc-world/platform-pure.roc`](../examples/roc-world/platform-pure.roc)
  (15 `plaza_*` exports, 7 callbacks, omitting `plaza_wants`), or
  [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc)
  (14 `web_*` exports + linear `memory`, 8 callbacks; see
  [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md)).
- **Scope boundary:** Distinct from native `x64musl` 3-callback stdio builds
  ([`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc),
  [`examples/roc-stdio/README.md`](../examples/roc-stdio/README.md)); the
  checker verifies only the core WebAssembly v1 header and SHA-256 digests and
  does not inspect runtime `wants` capability negotiation
  ([`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md),
  [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol)).

A receipt records this invocation and checks for drift; it is **not** signed,
does not authenticate the build host or compiler distribution, and does not
prove reproducibility or validate Wasm semantics. A later optimizer or stripper
changes the artifact and invalidates the hash. Default install,
post-processing, and runtime enforcement are follow-up work; keep the output
and its receipt together.

### Separate staged receipts

The graph attachment scanner accepts an optional explicit `--receipt-dir`
alongside `--wasm-dir`. This directory contains only producer-emitted
`<app>-web.provenance.json` files, not Wasm modules. Each supplied receipt
must be schema 2 or 3 and bind the matching staged module, source entry and
compiler pin. Unknown app IDs, nonregular files, ambiguous receipts and
a receipt whose staged Wasm is absent are rejected before output. Partial
receipt coverage remains honest: absent sidecars do not invent a compiler
digest. This is an opt-in transport endpoint, not a claim that older
cached releases or normal catalog producers already emit receipts.

For a clean, reviewed app web recipe, `build-app apps/calc-basic/web
"$work/bundle"` uses its ordinary build.sh and records the fresh final Wasm.
The absolute resolved ROC entrypoint, source entry and recipe are checked
before/after. The schema 2 bundle names final shipped bytes, not a raw
compiler artifact, full dependency closure or a signed attestation; it
relies on the reviewed recipe honoring ROC. Existing app output is refused
so an old cached module cannot be restamped. Copy the verified bundle's
module.wasm to the selected staged <app>-web.wasm and provenance.json to
the dedicated <app>-web.provenance.json receipt directory for graph intake.
This opt-in recipe mode does not alter normal shard builds or cache keys.

Separate receipt transport: `pkgs/id-explorer/browser_receipts.py` collects
run-local `roc-receipts-<shard>` directories alongside staged Wasm. A
receipt-enabled shard must supply its complete exact member set, each
binding the final selected bytes, source entry and compiler pin. A legacy
Wasm-only shard may still be absent; the command reports its missing apps
without retroactive receipts. The exclusive output directory holds only
verified receipts and is the graph scanner's optional `--receipt-dir`.
This collector is not yet wired into the normal shard scheduler.
