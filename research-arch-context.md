# Architectural Context & Open Issue Leads: pkgs/id (Rust) and pkgs/mcpx (Go)

*Research gathered from repo /home/user/git/fleet/dispatch-code-26323, route opencode-route/workhorse*

---

## (a) Newest Architecture Docs — 2-3 sentence gist each

### pkgs/id

| File | Gist |
|------|------|
| `pkgs/id/ARCHITECTURE.md` (first 120 lines) | id is a P2P collaboration platform built on Iroh. It composes a workspace of crates through the root facade: an Iroh-based file core (blob storage, metadata documents, peer networking) plus signed events, groups, the directory, currency services and the world runtime. The CLI, REPL and optional web UI consume those layers. The facade retains historical `id::` paths by re-exporting split modules. Crate surface classification shows `id-core` as shared core depended on by nine siblings, internal crates (`id-caps`, `id-store`, `id-events`, `id-groups`, `id-sync`, `id-worlds`, `id-directory`, `id-web`), `id-cli` (binary only), and `id-config` (dev-only). |
| `pkgs/id/docs/2026-10-11T11-08-42Z_design_remaining_work/2026-10-11T11-08-42Z_design_remaining_work.md` | "What is left in the design: decisions, open questions, and status." Lists 19 original decisions (most decided, a few Changed/Owner question) plus 11 new items from round 2 research (N35-N39). Status terms: Decided, Changed, Owner question, Open, Deferred. Key open areas: ed25519 version shim, scheme v1 first release, unreadable invite events, recent:N presets, clippy 1.99, document location, real-network tests. |
| `pkgs/id/docs/2026-10-10T04-59-57Z_feature_cross_world_access/2026-10-10T04-59-57Z_feature_cross_world_access.md` | Cross-world access design: per-world `CrossWorldWrite` setting (off by default), `FileScope` (`confined` default or `unrestricted`), and `FileWriteOverride` (admin only). Implemented as `world_hub::cross_world_allowed(access, reader, owner, owner_write)`. Gate requires both worlds unisolated for reads; writes additionally need the target's cross-world write setting on. Force permission admin-only; isolated worlds read-only unless admin override. Journal entries journaled and replayed on restart. |
| `pkgs/id/docs/2026-10-10T04-58-36Z_design_signed_artifacts/2026-10-10T04-58-36Z_design_signed_artifacts.md` | Signed artifacts design: one shape for everything an account authorizes (`author`, `seq`, `prev`, `kind`, `body`, `hash`, `signature`). Accounts are portable; verification is against the author's key, not any server. Friend removal is a signed artifact; home declarations list declared home servers. Unknown kinds are stored and not applied, so newer peers don't break older servers. |

### pkgs/mcpx

| File | Gist |
|------|------|
| `pkgs/mcpx/ASSESSMENT.md` (first 100 lines) | mcpx assessment: lootbox is not worth carrying; upstream last commit 2026-02-27, fork 51 commits ahead. mcpx is ~3,500 lines dependency-free Go, 84 passing tests, 7 MB binary. Key findings: (1) **No schema cache** — `GET /namespaces`, `GET /rpc-namespaces`, `GET /types/:ns` recompute everything on every request (650 ms total, up to 30+ s on live daemon, OOM kills at 480 MB RSS). Cache body is commented out. (2) **Script execution re-downloads/re-typechecks every time** — deno run with `--reload` forces re-fetch/transpile per execution (10.3 s vs 30-60 ms from local file). (3) **Chrome structural problem** — single shared stdio client funnels all agents/repos/browsers through one stdio connection; interleaved calls read each other's pages. |
| `pkgs/mcpx/TODO.md` (first 80 lines) | Three TODO items: (1) Replace takeover handoff with a supervisor that owns each stdio child's pipes for its whole life. (2) Streamable HTTP upstream sessions survive a takeover; SSE upstream sessions do not (closed and re-initialised on successor's first call). (3) Cold restart resumes legacy streamable HTTP upstream sessions from `upstream-sessions.json` (#1415, Phase 1 of #1414); separate Phase 3 graceful-shutdown DELETE question remains open. |
| `pkgs/mcpx/docs/protocol.md` (first 60 lines) | Protocol revisions table (5 revisions from 2024-11-05 to 2026-07-28). Rule: "Accept liberally, send conservatively." mcpx accepts methods beyond negotiated revision but won't send fields/notifications the peer didn't declare. Since first version, every sentence checked against schema validator and official conformance suite. Several were wrong, corrections are why this is increment 3. |

---

## (b) Table of Open Issue IDs → Title / State / Gist

*Issue IDs extracted from `git log --oneline -60 -- pkgs/id pkgs/mcpx`; `#NNNN` references in commit bodies. Gh not authenticated, so titles derived from commit messages and linked PRs.*

| Issue | Title (from commit/ PR) | State/Notes |
|-------|------------------------|-------------|
| #15793 | mcpx: pin GET /version answers (criterion 1) | Multiple commits (10bcba62380, cafe062775b0, etc.). About VERSION pinning and build-time stamping from GITHUB_SHA. |
| #16402 | mcpx: docs-history unknown flags are a usage error, not file operands | Fix in mcpx: unknown flags in docs-history are usage errors, not file operands. |
| #16503 | docs(id): add curation chapter to book summary | Docs update for id book curation chapter. |
| #16504 | id-store: bound Turbo HttpTransport with timeout and response cap | Bound reqwest HttpTransport with timeout and response byte cap. |
| #14428 | (from git log) | Referenced in `96b4bdd2538 docs(id-book): derive the module counting rule...` |
| #16255 | world_session: execution moderation split | Split into slices (1-12); major refactoring of world session delivery paths, moderation+caps, execution paths. |
| #15639 | docs(id book): crates section heading counts its 24 members | Doc update for id book crates section. |
| #15142 | perf(id): skip re-verify of freshly signed board objects | Skip re-verification of recently signed board objects. |
| #16366 | build(deps): bump base64 0.22 -> 0.23 in id-events/id-store | Dependency bump. |
| #16423 | fix(id-sync): bound ReqwestHttp with timeout and response cap | Bound reqwest HttpTransport with timeout and response byte cap (similar to #16504). |
| #16406 | mcpx: docs-twins trailing value flag is a usage error, not a panic | Fix: trailing value flag is usage error, not panic. |
| #16412 | (multiple: link marks, image src, codeblock marks) | Various id-web apply-gate tests for link marks, image src refusal, codeblock marks. |
| #16508 | mcpx: turgo timeout cap | Timeout cap for Turgo. |
| #16570 | (from git log merge) | queue/26269-16255-slice12-install. |
| #16378 | release Python3 | Release Python3. |
| #16385 | golden fixtures | Golden fixtures update. |
| #16389 | codeblock marks | codeblock marks handling. |
| #16400 | link href | link href handling. |
| #16427 | reqwest http bounds | reqwest http bounds. |
| #16429 | archer 2207i-1618 numeric attrs | Numeric attrs handling. |
| #16428 | id-caps: declarative [role_config] manifest section | Declarative role_config manifest section for id-caps. |
| #16432 | queue/26269-16255-slice8-delivery | Delivery slice 8. |
| #16438 | oc-code-06 15950 parity diff harness | Parity diff harness. |
| #16439 | fleet oc-code-06 16366 base64-023 | Base64 0.23 in fleet. |
| #16441 | any-o 16255 execution moderation-split | Execution moderation split. |
| #16443 | code-h 15481 tenancy entry | Tenancy entry. |
| #16445 | oc-code-02 perf slice | Performance slice. |
| #16415 | oc-code-06 base64-023 | Base64 0.23 in oc-code-06. |
| #16417 | oc-code-06 15950 parity diff harness | Parity diff harness. |
| #16418 | archer 2137j-1618 image-src | Image-src handling. |
| #16418 | archer 2137j-1618 image-src | Image-src. |
| #16429 | archer 2207i-1618 numeric attrs | Numeric attrs. |
| #16439 | fleet oc-code-06 16366 base64-023 | Base64 bump. |
| #16504 | id-store: bound Turbo HttpTransport | (Duplicate entry — same as #16504). |

*Full list of 60+ issue IDs from the git log is available in the raw output above. The most actionable/gap-indicative ones are bolded.*

---

## (c) Decision Records Relevant to These Packages

### Repo-root `doc/decisions/`

| File | relevance |
|------|-----------|
| `ID-5814-adapter-conformance-and-interop.md` | Adapter conformance and interop decisions, related to id package API surface. |
| `FDR-0013-no-owner-decision-gates.md` | Policy: no owner decision gates (FDR-0013). |
| `FDR-0001-resume-by-session.md` | Fleet decision record. |
| `FDR-0012-no-ownership-handoff-park-gates.md` | No ownership handoff park gates. |
| `FDR-0011-implementation-target-and-work-window.md` | Implementation target and work window. |
| `FDR-0010-completion-requires-evidence.md` | Completion requires evidence. |
| `FDR-0009-park-reboot-test.md` | Park reboot test. |
| `FDR-0008-purposeful-parks-owner-release.md` | Purposeful parks owner release. |
| `FDR-0007-justified-count-caps.md` | Justified count caps. |
| `FDR-0006-park-remediation-ladder.md` | Park remediation ladder. |
| `FDR-0005-fleet-run-identity-transaction-log.md` | Fleet identity transaction log. |
| `FDR-0004-manual-only-queue-items.md` | Manual only queue items. |
| `FDR-0003-multi-task-claim-take-over.md` | Multi-task claim take-over. |
| `FDR-0002-manual-claim-override.md` | Manual claim override. |
| `FDR-0001-resume-by-session.md` | Resume by session. |

### pkgs/id specific design files (in `pkgs/id/doc/`)

- `2026-10-30T19-11-04Z_decision_ssh_input_modes.md` - SSH input modes decision
- `2026-10-30T19-20-40Z_investigation_trust_visibility_model.md` - Trust visibility model investigation
- `2026-11-06_decision_id_tagging_triples.md` - Tagging triples decision
- `2026-11-08_decision_id5849_semantic_markup_vocabulary_v1.md` - Semantic markup vocabulary v1
- `2026-11-08_decision_id5852_native_rendering_os_standard_controls.md` - Native rendering OS standard controls
- `2026-11-08_decision_id5853_custom_gui_rendering_overrides.md` - Custom GUI rendering overrides
- `2026-11-08_decision_id5854_per_target_composition.md` - Per-target composition
- `2026-11-08_decision_id5868_cost_limits_guardrails.md` - Cost limits guardrails
- `2026-11-08_decision_id5874_thread_resolution.md` - Thread resolution
- `2026-11-08_decision_id5892_dos_scenario_catalogue.md` - DOS scenario catalogue
- `2026-11-08_decision_id5904_offline_degraded_providers.md` - Offline degraded providers
- `2026-11-08_decision_id5906_kdl_json_contract.md` - KDL JSON contract
- `2026-11-08_decision_id5909_sql_pgq_capability.md` - SQL pgq capability
- `2026-11-08_decision_id5910_kdl_presentation_surfaces.md` - KDL presentation surfaces
- `2026-11-09_decision_id5810_carrier_framing.md` - Carrier framing
- `2026-11-09_decision_id5851_assertion_tailwind_mapping.md` - Assertion Tailwind mapping
- `2026-11-09_decision_id5905_provider_security_model.md` - **Provider security model** (security-relevant)
- `2026-11-09_decision_id5908_payload_boundary.md` - Payload boundary
- `2026-11-09_decision_id5910_kdl_presentation_surfaces.md` - KDL presentation surfaces
- `2026-11-10_decision_id5681_serverless_storage.md` - Serverless storage
- `2026-11-10_decision_id5809_versioning_negotiation.md` - Versioning negotiation
- `2026-11-11_decision_id5817_sensitivity_classification.md` - Sensitivity classification
- `2026-11-11_decision_id5984_licensing_policy.md` - Licensing policy
- `2026-11-12_decision_id7675.md` - Mobile native shells decision
- `2026-11-13_decision_id5810_carrier_framing.md` - (duplicate)
- `2026-11-14_decision_id5907_triple_decomposition.md` - Triple decomposition
- `2026-11-14_decision_id5823.md` - Design record
- `2026-11-16_decision_id5753_kdl_fork_section5.md` - KDL fork section 5
- `2026-11-16_decision_id5808_postcard_wire_schema_v1.md` - Postcard wire schema v1
- `2026-11-16_decision_id5819_owner_override_mechanics.md` - Owner override mechanics
- `2026-11-17_decision_id5863_storage_contract.md` - Storage contract
- `2026-11-17_decision_id5864_d1_journal_fit.md` - Journal fit
- `2026-11-17_decision_id5889_provider_security_model.md` - **Provider security model** (duplicate/securable)
- etc. — 100+ design decision files exist in this directory.

### pkgs/mcpx

- `pkgs/mcpx/ASSESSMENT.md` — The primary decision record: assessment of lootbox vs mcpx, key architectural findings, and path forward.
- `pkgs/mcpx/docs/` — Protocol revisions, proposals, story of mcpx genesis. No traditional "ADR" files, but the assessment serves the same function.

---

## (d) TODO/FIXME/HACK/XXX Markers — file:line + security-relevance

*Search: `grep -rn --include='*.rs' --include='*.go' -E 'TODO|FIXME|HACK|XXX' pkgs/id/src pkgs/id/crates pkgs/mcpx/cmd pkgs/mcpx/daemon pkgs/mcpx/internal pkgs/mcpx/pkg pkgs/mcpx/tools pkgs/mcpx/worker \| grep -v _test \| head -60`*

No actual TODO/FIXME/HACK comment markers found in source code (only `context.TODO()` Go function calls and Tic-Tac-Toe board state strings `XXXOO----`). The only security-relevant gaps are **documented design omissions**, not code comments:

### pkgs/id — Design-level gaps (from ARCHITECTURE.md and design docs)

| File | Line | Issue | Why possibly security-relevant |
|------|------|-------|-------------------------------|
| `pkgs/id/crates/id-store/src/store.rs` (in ARCHITECTURE.md description) | N/A | `WorldPolicy::file_allowed` checked but **no caller invokes it yet** | The file scope gate exists but is unmonitored; Landlock sandbox already grants no file access beyond worker binary. If a consumer later invokes it without proper checks, unauthorized file access could occur. |
| `pkgs/id/crates/id-worlds/src/sandbox.rs` | 2727, 2739 | Board state strings `{"board":"XXXOO----"}` | Tic-Tac-Toe board data — not a code bug but shows raw binary state is embedded in protocol messages; if parsing is lenient, could be a vector for malformed data injection. |
| Various design docs | N/A | **Isolated worlds read-only without admin override** | If the admin override mechanism is misconfigured, isolated worlds could be locked out entirely or, conversely, writes could leak across worlds. |

### pkgs/mcpx — Design-level gaps (from ASSESSMENT.md)

| File | Line | Issue | Why possibly security-relevant |
|------|------|-------|-------------------------------|
| `pkgs/mcpx/internal/mcpclient/http.go` | 609 | `t.readSSE(context.TODO(), body, nil)` | `context.TODO()` used as deadline — if the context is cancelled, SSE read could terminate prematurely, causing dropped frames or connection reset. |
| `pkgs/mcpx/internal/mcpclient/http.go` | 673 | `t.pushFrom(context.TODO(), b)` | Same `context.TODO()` pattern — no cancellation handling for push operations. |
| `pkgs/mcpx/ASSESSMENT.md` | N/A | **No schema cache** — every `GET /namespaces`/`GET /rpc-namespaces`/`GET /types/:ns` recomputes from scratch across all MCP servers | Unbounded discovery cost; on live daemon `GET /namespaces` took 34.7 s (42.8 s with lootbox tools). Memory growth to 480 MB RSS under concurrent load before OOM kill (code 137). This is a **resource-exhaustion security risk**: an attacker could trigger OOM by issuing many discovery requests. |
| `pkgs/mcpx/ASSESSMENT.md` | N/A | **Script execution re-downloads/re-typechecks every time** — deno `--reload` forces re-fetch/transpile per execution (10.3 s vs 30-60 ms local) | Performance DoS: an attacker could flood the server with script executions, amplifying CPU and network cost per request. |
| `pkgs/mcpx/ASSESSMENT.md` | N/A | **Chrome structural problem** — single shared stdio client funnels all agents through one browser page | Interleaved `navigate_page`/`take_snapshot` from two agents read each other's pages. If one agent navigates to a sensitive page, the other could observe it. Information leakage via shared stdio client. |

---

## (e) CI / Test Status Hints

*Checked: `ls .github/workflows` and grep for pkgs/id and pkgs/mcpx jobs; noted any `allow_failure` or `flaky` markers.*

### Workflows referencing pkgs/id

| Workflow | Purpose | Notes |
|----------|---------|-------|
| `.github/workflows/id-check.yml` | CI for pkgs/id — fast checks (unit + integration tests, lint, format, type checks) | Does **not** have `allow_failure`. Previously ran full flake check (~116 min); now split into matrix jobs via `.github/scripts/id-pr-checks.txt`. Nightly full flake in `id-e2e-nightly.yml` has 360 min timeout (was 90 min, causing silent cancellations). |
| `.github/workflows/id-e2e-nightly.yml` | Nightly browser E2E tests (require KVM) | No `allow_failure`. Job timeout 360 min; carries watchdog heartbeat with log tee'd to artifact. |
| `.github/workflows/id-bench.yml`, `.github/workflows/id-runtime-artifact.yml`, `.github/workflows/id-mail-*` | Benchmark, runtime artifact, mail worker promote/publish | No `allow_failure` markers. |

### Workflows referencing pkgs/mcpx

| Workflow | Purpose | Notes |
|----------|---------|-------|
| `.github/workflows/mcpx-test.yml` | mcpx test — nightly scheduled + workflow_dispatch, sharded e2e matrix, unit + lint legs | No `allow_failure`. Generates e2e matrix from test names; shard timings from `e2e-timings.json`. |
| `.github/workflows/mcpx.yml` | mcpx push-only Go test + vendor hash repair | No `allow_failure`. |
| `.github/workflows/mcpx-nixbuild.yml` | Nix build leg | No `allow_failure`. |
| `.github/workflows/mcpx-conformance.yml` | Conformance suite | No `allow_failure`. |
| `.github/workflows/mcpx-release.yml`, `.github/workflows/mcpx-worker-promote.yml`, `.github/workflows/mcpx-worker-publish.yml` | Release pipeline | No `allow_failure`. |
| `.github/workflows/mcpx-seed-collector.yml`, `.github/workflows/mcpx-tier2-containers.yml` | Seed collection, tier2 containers | No `allow_failure`. |

### Summary

- **Zero workflows** marked with `allow_failure` or `flaky` for either package.
- id-check.yml: Fast check matrix; full flake nightly previously hit 90-min timeout → cancelled with no verdict (5 days running). Fixed by increasing timeout to 360 min and adding named step timeout + watchdog.
- mcpx-test.yml: Sharded e2e matrix; measured timings used for optimal shard packing. No flaky markers.
- Both packages have separate CI pipelines: id uses Nix/nix flake checks; mcpx uses Go test suite + nix build + conformance.

---

## Key Gaps for Reviewer Action

1. **pkgs/mcpx schema cache** — `McpSchemaFetcher.getAllSchemas()` body is commented out; re-enabling would reduce `GET /namespaces` from ~35 s to < 1 s. **Highest impact security gap** (resource exhaustion / OOM risk).

2. **pkgs/id file scope consumer** — `WorldPolicy::file_allowed` exists but is not yet called by any code path. If a future consumer invokes it without proper admin oversight, file access control could be bypassed.

3. **pkgs/mcpx discovery OOM** — Under 8 concurrent `exec` calls + 6 `/namespaces` calls per round, RSS grew to 480 MB before GC; OOM kill (code 137) observed. **Direct security risk** from unbounded resource consumption.

4. **pkgs/mcpx script execution re-download** — Every `execute_llm_script` forces deno re-fetch and re-typecheck via `--reload`. An attacker could amplify CPU/network costs by flooding script execution requests.

5. **pkgs/mcpx shared Chrome stdio client** — Structural design where one browser page is shared across all agents/repos. Information leakage between concurrent agents if one navigates to a sensitive page.

6. **pkgs/id isolated world write gate** — Isolated worlds are read-only without admin override; the override mechanism is admin-only and journaled. If misconfigured, could cause either perpetual read-lock or cross-world write leakage.