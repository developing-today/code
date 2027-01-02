# Tests

Rust integration tests for the `id` crate. The layers, and when each runs, are
in the
[testing reference](../../../doc/2026-03-29T00-00-00Z_reference_testing_architecture/2026-03-29T00-00-00Z_reference_testing_architecture.md).

## Files

- `cli_integration.rs`: the `id` binary as separate processes. The `serve_tests`
  module needs the network and is skipped by `just test-sandbox`. The world tests
  skip, with a message, when `examples/roc-world/targets/wasm32/host.wasm` or a
  Roc binary is missing.
- `remote_write_access.rs`: remote writes over QUIC on loopback, with write
  authorization.
- `tuple_properties.rs`: property tests for the tuple encoding in `crates/id-core/src/tuple.rs`,
  and a fixed-seed fuzz run.
- `chain_properties.rs`: property tests for the event header in `crates/id-store/src/chain.rs`:
  round trips, canonical re-encoding, the `after` limit, and a decoder that never
  panics.
- `regression_replay.rs`: replays every case in `regressions/`.
- `crash/`: the crash-safety gate for redb (plan P1.4). A fault model behind
  `redb::StorageBackend` cuts the power at a storage call of a 50-transaction
  workload, and the oracle checks the reopened state. `corpus.tsv` is the static
  replay list. See `crash/main.rs`. `crash/store.rs` is the event store's first
  creation (plan P1.3): a simulated directory with its directory steps as crash
  points, and the in-place control that must fail. `crash/identity.rs` and
  `crash/identity_corpus.tsv` run the same crash gate for the identity store
  (plan P1.10; requires `--features web`).
- `common/mod.rs`: the tuple checker shared by the property tests and the replay.
- `common/chain.rs`: the event decoder's contract, shared the same way.
- `regressions/`: checked-in failing cases. See its [README](regressions/README.md).
- `e2e_multiplatform/`: zero-dependency Node 22 multi-platform opaque-box E2E harness. See its [README](e2e_multiplatform/README.md).
- `operation-path-inventory.md`: operation-path gating inventory for admission/bypass coverage.
- **Major integration test families (`911` top-level `*.rs` suites total):**
  - `spec_table_*.rs` (`177`): spec-table contract tests across `id-core`, `id-store`, `id-caps`, `id-sync`, `id-events`, and `id-worlds`.
  - `events_*.rs` (`137`): event-store admission, batch, body, and shared-pipeline suites.
  - `admission_*.rs` (`102`): admission gate, policy epoch, durable ledger, prepare/outbox hook, and rebind/reauth suites.
  - `backup_*.rs` (`70`): backup and delete admission, durable outbox, and replay suites.
  - `meta_protocol_*.rs` (`66`): meta-protocol admission and hook suites.
  - `sync_*.rs` (`66`): sync admission and shared-pipeline suites.
  - `friend_envelope_*.rs` (`65`): friend-envelope admission and lifecycle suites.
  - `hosted_*.rs` (`63`): hosted import/export admission and binding attestation suites.
  - `signed_envelope_*.rs` (`35`): canonical CBOR wire separation, tamper, and conformance suites.
  - `config_*.rs` (`13`): configuration precedence, namespaces, rollout, and storage suites.
  - `malformed_corpus_*.rs` (`7`): malformed wire, CBOR, and truncation corpus suites.
  - `super_e2e_*.rs` (`6`): end-to-end core, pairwise, scale, web-runs, and selftest suites.
  - Standalone contract/conformance suites (`104` others, including `embedder_boundary.rs`, `mcp_bridge_e2e.rs`, `mcp_spike_e2e.rs`, `shared_worlds_conformance.rs`, `postgres_conformance.rs`, `store_authority_contract.rs`, `first_app_poc.rs`, `voiding_scenarios.rs`, `delegation_voiding_scenarios.rs`, `membership_properties.rs`, `tag_claims.rs`, and `tag_index.rs`).

## Planted-bug check (#1395, #1421)

The plan of record (P2.3/P2.8) requires more than property tests: a planted
bug in the voiding/frontier logic must actually fail the suites, so the
suites cannot silently pass a broken implementation.

- Run it on demand: `just planted-bug-check`, or directly
  `tests/planted-bug-check.sh`.
- The script first requires the unmutated baseline to pass, then applies
  each named mutation from `tests/planted/` one at a time and requires the
  relevant suites to FAIL, restoring the mutated files after every run:
  - `voiding-authority.patch`: the resolver-filter verdict in
    `Membership::is_effective`
    (`crates/id-core/src/membership/layer.rs`) is inverted, so the
    concurrent operations of a removed member take effect instead of
    being voided. Caught by `voiding_scenarios` (seven S2 tests fail
    with it planted). Plant history (task 6582): mutations at
    `Engine::void` in `crates/id-events/src/groups/delegation.rs` SURVIVED these suites —
    they exercise authority voiding through the event store (membership
    adds and content) and have no delegation-grant coverage, so they
    never reach `Engine::void`; the plant moved to the exercised path.
    The delegation-grant gap was closed by #7071: see the
    `delegation-voiding` plant below.
  - `delegation-voiding.patch`: the strong-removal gate at
    `Engine::void` (`crates/id-events/src/groups/delegation.rs`) is inverted, so a grant
    concurrent with its grantor's removal stands under strong remove and
    is voided under weak remove. Caught by `delegation_voiding_scenarios`
    (#7071), which judge a grant, its grantor's concurrent removal, and
    the grantee's onward operation through the groups fold — the
    delegation-grant coverage the voiding suites never had.
  - `frontier-mapping.patch`: a group operation no longer contributes
    itself to the auth frontier (the mapping test in
    `CausalIndex::combine`, `crates/id-core/src/membership/frontier.rs`).
    Caught by the `membership::frontier` unit tests and
    `membership_properties` / `membership_scenarios`.
  - `tag-fold-clear.patch`: the causal-past filter in `live_claims`
    (`crates/id-store/src/tag_claims.rs`) is inverted, so a clear removes exactly the
    claims its author had NOT seen and keeps the ones it had — both
    halves of the tag observed-remove rule (plan P5.1, §13 layer 11,
    #1421). Caught by the `tag_claims` unit tests in `crates/id-store/src/tag_claims.rs`
    (the compacted-fold pair) and by the `tag_claims` / `tag_index`
    integration suites (the live-set oracle property under any delivery
    order and the compacted-fold agreement property).
- Exit 0 means baseline green and every planted bug caught; exit 1 names a
  mutation that survived (a real test gap); exit 2 means the baseline is
  red, a patch no longer applies, or a mutated file was dirty.

## Running

- `just test-full`: the complete Rust suite, then the regression replay and the
  tuple property tests at a higher case count.
- `cargo test --test tuple_properties`: the property tests alone.
  `PROPTEST_CASES` raises the proptest case count, and `ID_TUPLE_FUZZ_CASES`
  raises the fixed-seed run.
- `cargo test --test regression_replay`: the replay alone.
- `cargo test --test crash`: the sampled crash sweep, the lying-sync control, and the corpus replay.
- `just crash-gate`: every crash point of the redb crash model, and the full control, in release.
- `cargo test --all-features -- --ignored`: tests quarantined with
  `#[ignore = "<reason>"]`.

## Conventions

- Test function names start with `test_`, as `pkgs/id/AGENTS.md` requires.
- Test modules and test crates allow `clippy::unwrap_used` and
  `clippy::expect_used`.
- A test that touches the network or starts a process must have a deadline, so a
  hang fails the test instead of blocking the run.

## Scheduled CI

In GitHub Actions, [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (inventoried in
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) Surface 4) runs daily at 08:41 UTC
(`41 8 * * *`) and on `workflow_dispatch` (5–60 minute per-job timeout;
no `push` or `pull_request` triggers). It executes `guard`, `world-snapshot-arm64`
(native arm64 snapshot determinism test on scheduled runs and full dispatches),
`no-world`, `preflight`, `warmup-cargo-deps` (pre-building shared Crane
`cargoArtifacts`), and parallel Nix flake checks ([`pkgs/id/flake.nix`](../flake.nix))
covering all 47 checks in `.github/scripts/id-pr-checks.txt` across `lint-and-static`
(18 fast lint, static, and web checks) and `check-matrix` (23 checks, with the 3
duplicate `crash-gate-{sweep,control,ingest}` aliases deduplicated into
`crash-gate-sampled` and `clippy-{native-shell,bevy-bridge,bevy-presenter}`
deduplicated into their paired `test-*` checks),
aggregated by `full-flake-check` (the 8 heavy checks `test-e2e`, `planted-bug-check`,
`nixos-serve`, `nixos-world-host`, `nixos-e2e`, `nixos-playwright-e2e-chromium`,
`nixos-playwright-e2e-firefox`, and `nixos-integration` run in `.github/workflows/id-e2e-nightly.yml`),
plus `source-contracts` (10 min, Sprite Studio node tests, CHIP-8 /
fantasy-console / license / Roc UX / Roc package module checks, and
`test_collab_graph_schema.py`). On `workflow_dispatch`, it also runs four
dispatch-only jobs: `native-formats` (45 min, `id-wire`, `id-pcap`, and
`id-import-local` manifest intake tests), `firmware-host` (45 min,
FakeDevice firmware conformance), `atlas-notes-hosts` (60 min, Atlas Notes
browser and terminal hosts), and `app-browsers` (60 min, Playwright Meeting
Planner and Study Cards checks).

Update [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) (Surface 4) in the same pass
whenever this schedule or entrypoint changes.

## Plaza, Web Wasm, and Stdio ABI Cross-References

World integration suites (including `cli_integration.rs` world tests and `e2e_multiplatform/`) exercise guest artifacts against the pinned platform ABI contracts:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
- **ABI version & capability governance:** `roc-world` exports `plaza_abi_version() -> 1` plus paired profile getters (`plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`), `roc-web-wasm` exports `web_abi_version() -> 1`, both expose 8 `roc_*` callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), and runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
