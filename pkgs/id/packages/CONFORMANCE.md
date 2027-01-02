# Roc package conformance evidence

The static `scripts/roc-kit.py packages` inventory lists exports, import
claims and candidate consumer manifests. An import in a manifest is not
proof that a test ran or that every exposed operation was tested.
The zero-dependency claim and import tier are distinct: the latter is the
existing source guard classification, not a runtime effects analysis or
permission grant. A passing witness does not establish purity.
JSON schema 2 records both fields and verifies them against current source;
read older schema 1 receipts using their exact recorded checkout.

On an authorized Fleet runner, with the pinned `roc` on PATH and a clean
checkout, run from `pkgs/id`:

```sh
record=$(mktemp)
python3 -B scripts/roc_package_conformance.py record --format json \
  --package id-calendar-recurrence --package id-layout > "$record" &&
python3 -B scripts/roc_package_conformance.py render "$record"
```

`record` requires either one or more `--package PACKAGE` flags or
`--all-dedicated` (mutually exclusive) to run every discovered dedicated
fixture; before a full `--all-dedicated` capture, prepare the ignored sprite
gallery with `packages/id-sprites/ensure-gallery.sh` in the pinned build
environment. `record --format` defaults to `markdown` (or pass `--format json`).

`render` checks freshness before printing the table and does not rerun the
consumer suites. Use `check` for freshness alone, or `record --format markdown`
for a one-step run and table. Rendering (like checking) is not a test verdict;
keep the preceding `record` exit status in any publishing step.
When publishing selected packages, pass `--require-passed PACKAGE` to
`render`, `check`, or `combine` (repeat for each required package), or pass
`--require-all-passed` to require a passing recorded witness for every package
in the inventory. A missing pass returns an error before rendering any table or
writing a combined record; it does not rerun tests.
Both formats list the full inventory. A selected fixture is marked
`suite-passed` only when its invocation succeeds with a positive Roc
test total. The count is **aggregate**, including dependencies; it does
not independently show which assertions ran in the dedicated fixture. The recorder
prefers a package's own `tests/package.roc`. A known dedicated external fixture,
like the Portions suite, also qualifies if the inventory observes its import.
A package with only shared fixtures remains `no-dedicated-fixture`, a failing
or timed-out selected fixture is recorded as `failed`, and unselected packages
remain `not-run`. A selected unavailable fixture, timeout, or failed suite
causes a nonzero exit.

Keep this evidence with the CI run rather than committing a supposedly
permanent pass. `check` verifies the JSON schema, exact Git revision,
pinned compiler version and current exports. It refuses dirty source or
a mismatched checkout. It is a freshness check, not a signature; use the
runner log and artifact to establish that the command actually ran.
A successful freshness check does not mean every suite passed.

## Combine separate runner receipts

Use `combine` when two runners tested different packages from the same exact
commit with the same pinned Roc version. Keep each successful capture and its
runner log. Transfer the JSON files to a clean checkout of that commit, then
run:

```sh
python3 -B scripts/roc_package_conformance.py combine pig.json pong.json \
  --require-passed id-pig --require-passed id-pong > combined.json &&
python3 -B scripts/roc_package_conformance.py render combined.json \
  --require-passed id-pig --require-passed id-pong
```

Each required package needs a passing witness in the **combined** record, not
every individual file (use `--require-all-passed` to require every package in
the inventory). The command fails before writing a record if a required
witness is missing, the inputs disagree about a fixture, or the evidence is
stale. Combining does not rerun suites, establish provenance, or add counts
from repeated captures; preserve the independent runner logs.

## Host ABI & Platform Contract

- **Pure Roc package conformance scope:** Packages under `pkgs/id/packages/` are pure Roc libraries tested on an authorized Fleet runner via `scripts/roc_package_conformance.py`; they do not expose a standalone Wasm or native host ABI and declare no runtime capabilities.
- **Downstream host ABIs:** Apps composing these packages bind one of the three living host contracts: the 16-export [Plaza ABI v1](../examples/roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), the 14-export [`roc-web-wasm` ABI v1](../examples/roc-web-wasm/ABI.md) (`web_abi_version() -> 1`), or the 3-callback native `x64musl` stdio platform ([`../examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc)).
- **Capability governance:** Runtime capability negotiation (`wants`) for host-bound apps is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [Scripts Test Workflow](../../../.github/workflows/scripts-test.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`, covering `pkgs/id/packages/` witness exports.
- [ID Workspace Checks](../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (`08:41 UTC`) plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification contract.

## Checked-in extraction catalogue

The stable source inventory is `packages/packages_inventory.json`. From
`pkgs/id`, regenerate it after package exports, import tiers or fixture paths
change and check it against the tree:

```sh
python3 -B scripts/roc-kit.py packages --catalog-json > packages/packages_inventory.json
python3 -B scripts/roc-kit.py packages --check-catalog
```

The catalogue contains fixture locations and a gap flag, not a test verdict.
Use the exact-revision conformance recorder above to prove actual consumption.
