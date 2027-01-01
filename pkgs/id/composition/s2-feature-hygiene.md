# S2 feature hygiene record

Date: 2026-11-24. Slice of developing-today/code#14056, plan §7.4 / §10.

## Decisions and changes

- Pinned `resolver = "3"` in the workspace manifest.
- Removed `id-web/sandbox`, rather than forwarding it. Inspection of all
  eight `#[cfg(feature = "sandbox")]` sites in `id-web/src/world_ws.rs`
  showed they gate test-only helpers/tests. Production code has no sandbox
  cfg dependency. The web crate's `id-worlds` dev-dependency already enables
  `sandbox` and `test-utils`, so tests retain execution support.
- Kept member defaults as-is and documented their divergence: `id-caps`
  defaults to `sandbox`; `id-cli` and `id-core` now default to
  `world-state,sandbox-exec` (updated from the pre-rename `world`/`sandbox`
  names). The root facade sets `default-features = false` on each member
  dependency and owns the effective build defaults (`world-state`,
  `sandbox-exec`).
- Added `composition/variants.toml` as the source for the shipped `web` and
  `lib` feature sets and root defaults. Nix reads the TOML, while just and
  `scripts/build.sh` use `scripts/variant-features.sh`. Validation check 8
  pins the root defaults, declared feature names, and these consumers.
- Updated `catalogue.toml` and this directory's README to record the resolved
  web gap. `default.nix` remains a legacy, unreferenced consumer and is not a
  shipped variant definition.

## Verification

- Variant helper (`scripts/variant-features.sh`) outputs
  `web,sandbox-exec,ssh,world-state` (`web`), `sandbox-exec,world-state`
  (`lib`), `web,ssh` (`web --minus-defaults`), and empty output for
  `lib --minus-defaults` (#24074); unknown variants/options fail.
- Nix evaluation of `id-lib` and the variant TOML expression succeeds.
- `just --fmt --check` and `just --dump` pass. `just just-recipes-check`
  passes after regenerating `just-recipes.json` (which also catches up
  main's stale entries: `test-sketch`, rust-cells/sketch example tests).
- The S2 done check verified 2026-11-24 on current `origin/main` plus this
  slice: the upstream `cargo check -p id-store` blocker (#14315, fix #14325)
  is resolved — Fleet Actions run 45440505886 (`cargo check -p id-store` on
  developing-today/code) succeeded, and `cargo check -p id-web --all-targets`
  passes locally. `cargo tree -e features -p id` for the Nix invocation
  (`--features web,sandbox-exec,ssh,world-state`, defaults on) and the cargo invocation
  (`--features web,ssh`, defaults on) is byte-identical (6201 lines each);
  `nix eval` of `id-web`/`id-lib` `buildFeatures` returns the variant sets
  from the single source. `validate.py`, `build-sh-test.sh`, and
  `golden/recheck.sh` (canonical bytes and BLAKE3 hash) all pass.

## Plaza, Web Wasm, and Stdio ABI Cross-References

Sandbox feature gating in `id-worlds` governs the host-side Wasm guest execution layer; all three Roc platform ABIs in `pkgs/id` are specified and wired at:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).

## Capability, Schedule, and Exchange Cross-References

- **Capabilities & wants protocol (`id-caps`):** [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) defines the capability and want negotiation contract paired with composed ID builds.
- **CI schedule coverage:** [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5–60 min` per-job timeouts) executes the `pkgs/id` verification matrix, tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md) specifies the producer/consumer exchange layout for living specification updates.
