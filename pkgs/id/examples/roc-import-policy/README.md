# Roc import policy fixtures

The compile-fixture matrix of the package-import policy design
(`#5994` §4), wired for the Roc library import gate built by `#5956`
§7 (`#10027`). Each case pins its diagnostic — the gate subreason and
the exact excess set — as its oracle; a refusal for an unrelated
reason is a failing fixture, not a passing policy test.

## How it runs

- [`fixtures.json`](fixtures.json) — the 12 policy fixture cases. Executed by the `id-caps` integration
  test `crates/id-caps/tests/roc_import_policy.rs`, which runs the
  real pipeline per case: manifest parse (step 1) → transitive
  resolution (step 2) → import gate (step 3).
- `roc-import-policy-test.sh` — the example-level runner; invoked by
  `pkgs/id/scripts/roc-test.sh` when cargo is on PATH (roc-test.sh
  says so explicitly when it is not, rather than skipping silently).
- The matrix's two Roc-compile negative fixtures — missing module and
  wrong signature — are the `roc-cap-demo` tests
  (`examples/roc-cap-demo/roc-cap-demo-test.sh`), the baseline the
  design names as this contract's first two fixtures; they stay there
  and are not duplicated here.

## Case forms

A manifest is given either as `kdl` (parsed by the step-1 parser,
fail-closed against the catalog) or as a `record` (fields carried
directly). The `record` form stands for a manifest parsed against a
different catalog vintage: parse-time validation is catalog-relative,
and the gate re-checks requirements against the catalog the world is
compiled against (`#5956` §3) — which is exactly when a requirement
can reach the gate naming no current catalog entry.

## Row status (against `#5994` §4)

- **Pure positive control** — executable (`pure-positive`).
- **Standard-dependent** — executable positive and negative
  (`standard-positive`, `standard-negative-not-on-platform` — the
  `#5956` §5 worked example — and `standard-negative-not-requested`),
  plus the transitive-closure row
  (`transitive-negative-not-on-platform`).
- **Scratch-filesystem / host-read negatives** — specified in §4 as
  "make executable when the provider exists". No filesystem provider
  exists in the current catalog, so `fs.read` (`scratch-fs-negative`)
  and `fs.host_read` (`host-read-negative`) name no catalog entry and
  the gate refuses them as `unknown_requirement`. When those providers
  land, their oracles move to `not_on_platform` against the
  standard-only surface; until then the fixtures pin the current,
  specific refusal — never a generic compile failure.
- **Outbound-network negative** — `net.connect` (`net-negative`) is
  registered in the catalog but absent from `standard_surface`, so the
  gate refuses it as `not_on_platform`.
- **URL provenance** (`#5956` §4) — `url-declared-only-refused` /
  `url-declared-only-allowed` pin the declared-not-checked rule and
  the checked-requirements policy.
- **Declaration mismatch** (`#5956` §3 check 3) —
  `declaration-mismatch` pins discovered-used ⊄ declared.
- **Capability-certification policy** — `uncertified-empty-used-set`
  pins `uncertified_used_set`: an uncertified empty `discovered_used`
  set is not treated as certified empty and is refused.

## Fixture catalog & oracle schema ([`fixtures.json`](fixtures.json))

- **Top-level parameters:** `catalog_version = "2026-11"` and `standard_surface = ["RocCap", "records.read", "chat.say", "time.now", "players", "random.u64"]` (6 entries).
- **Per-case fields:** `case`, `matrix`, `import`, `platform`, `world_requested`, `require_checked`, `discovered_used`, `discovered_used_certified`, `manifests`, and `expected` (`outcome`: `"accepted"` or `"refused"` with `failures: [{"subreason", "excess"}]`).
- **Pinned outcomes across the 12 cases:** `3` accepted (`pure-positive`, `standard-positive`, `url-declared-only-allowed`) and `9` refused covering `6` distinct subreasons:
  - `not_on_platform`: `standard-negative-not-on-platform` (`["RocCap", "records.read"]`), `transitive-negative-not-on-platform` (`["chat.say"]`), `net-negative` (`["net.connect"]`).
  - `not_requested`: `standard-negative-not-requested` (`["chat.say"]`).
  - `unknown_requirement`: `scratch-fs-negative` (`["fs.read"]`), `host-read-negative` (`["fs.host_read"]`).
  - `unverified_provenance`: `url-declared-only-refused` (`["records.read"]`).
  - `declaration_mismatch`: `declaration-mismatch` (`["time.now"]`).
  - `uncertified_used_set`: `uncertified-empty-used-set` (`[]`).

## Host ABI & Platform Contract

- Enforces package-import capability admission upstream of guest instantiation
  for the capability protocol documented in
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol),
  and complements the Roc-compile negative fixtures in
  [`../roc-cap-demo/roc-cap-demo-test.sh`](../roc-cap-demo/roc-cap-demo-test.sh).
- Exercises the Rust `id-caps` manifest-parse, transitive-resolution, and
  import-gate pipeline directly without invoking `plaza_*` Wasm exports or the
  browser host contract in [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md).
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`, audited at `b29a74a6a808`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` (including `id-caps` import-policy tests) is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
