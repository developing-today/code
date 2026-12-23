# id-browser — IndexedDB request-batch adapter

The browser record-store profile is adopted for the checked request-batch subset in #9082. Chromium runs the shared port-v1 fixture (contract version 2) against real IndexedDB. Applications opt in explicitly.

## The adapter

`src/indexeddb_store.ts` implements a **request-batch** store over
raw IndexedDB (`PORT_CONTRACT_VERSION = 2`):

- Every commit hands the adapter the full write set up front; the
  adapter places all requests — the operation-ID dedupe probe, the
  writes, and the operation-ID record — synchronously inside a
  single transaction that may span every object store of the
  database (`atomic_scope: "whole-database"`).
- No transaction handle ever escapes to the caller, so the adapter
  never advertises — and cannot express — a long-lived async
  transaction. (An IndexedDB transaction goes inactive when its
  task ends; the conformance suite demonstrates the engine's
  refusal — an `InvalidStateError` — for a request placed too
  late.)
- Commits are deduplicated by stable operation ID inside an
  internal metadata object store (`__port_meta`, reserved and
  refused if requested as a user namespace) within the same
  transaction as the writes. The commit outcome is definitive
  (`commit_ambiguity: "definitive"`); a lost commit is retried as a
  new operation under the same ID (`retry_rule: "retry-as-new-operation"`).
- The adapter advertises `optional_capabilities: ["store.scan",
  "store.txn.multi-record", "store.txn.whole-database"]`. Capability
  negotiation refuses before any write with `PortRefusal` kinds
  (`"unsupported-capability"`, `"version-mismatch"`,
  `"conditional"`, or `"limit-exceeded"`), mirroring the Rust port
  contract (`id-core::port::negotiate`).

## Running the evaluation

```sh
npm test        # runs: node --experimental-transform-types --test test/indexeddb_conformance.test.ts
npm run typecheck  # runs: tsc --noEmit
```

The default run (`ID_INDEXEDDB_ENGINE=chromium` or unset) needs a
Chromium binary on `PATH` (or `CHROMIUM_BIN` set); it drives
headless Chromium over CDP using only Node builtins, serves the
adapter and driver type-stripped from their TypeScript sources, and
runs the shared fixture vectors twice (determinism), checking every
observation three ways: adapter, fixture expectation, and an
independent reference model. It also runs all eight Chromium engine
probes in `test/browser_driver.ts` — `transactionLifetime`,
`reopenValue`, `abortedBatch`, `concurrentBatch`, `upgrade`,
`storage`, `metaNamespace` (verifying `"__port_meta"` refusal with
`PortRefusal("unsupported-capability")`), and `draftStore`
(exercising `pkgs/id/web`'s production `DraftStore` over
`IndexedDbStore`: offline write, load, list, sync/conflict/none
decisions, close/reopen persistence, and clear) — and prints the
verdict (engine, proposed capability report, probe results) as JSON.

## Supported scope

The shared fixture names the active indexeddb profile and gives each
divergent step its own expected observation. The suite checks the adapter
descriptor against that report, compares the two complete traces and separately
forces a transaction abort. Writes across stores and the operation-ID record
must roll back together. Retrying the same ID with valid values then commits.
Two independent connections also submit the same immutable batch concurrently;
both complete with matching state across namespaces. Replaying that ID after a
later operation must leave the later values intact. This probes connection
concurrency, not separate-tab scheduling or browser-process restart.

The measured persistence scope is a database close/reopen and a version upgrade
in Chromium. The origin may lose its storage through eviction or explicit
clearing. The suite reports the permission returned by the browser. It supplies
no guarantee of power-loss durability or protection against quota pressure.
Firefox, WebKit and a user-facing store selection require their own evidence.

### Gecko and WebKit shared-vector checks

Install the locked dependencies from `../e2e` (`pkgs/id/e2e/package.json`)
and its Playwright Firefox and WebKit builds. Then, from `pkgs/id/browser`, run:

```sh
ID_INDEXEDDB_ENGINE=cross-engine npm test
# or directly:
ID_INDEXEDDB_ENGINE=cross-engine node --experimental-transform-types --test test/indexeddb_conformance.test.ts
```

Use `firefox` or `webkit` instead of `cross-engine` for a single engine.
These checks run the same IndexedDB fixture vectors twice and compare both
traces, the final scans and the capability report with the shared fixture and
reference model. They print the browser versions and vector counts. This is
not a Safari product certification or evidence for Chromium's additional
lifecycle, quota, reserved-namespace and production draft probes.
