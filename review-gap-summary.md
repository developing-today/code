# Reviewer Gap Summary: pkgs/id & pkgs/mcpx

*Compiled for targeted actionable-gap review. Route: opencode-route/workhorse.*

---

## Top 3 Actionable Gaps

| Rank | Package | Gap | Impact | Effort |
|------|---------|-----|--------|--------|
| 1 | **pkgs/mcpx** | **Re-enable schema cache** — `McpSchemaFetcher.getAllSchemas()` body is commented out; every discovery request recomputes from scratch across all MCP servers, causing 35+ s latency and OOM risk (RSS 480 MB under concurrency). | **Critical** — resource exhaustion / Denial-of-service via repeated discovery requests. | Low — uncomment + re-add cache infrastructure. |
| 2 | **pkgs/mcpx** | **Script execution re-downloads/re-typechecks every time** — `execute_llm_script` forces deno `--reload` per call (10.3 s vs 30-60 ms from local file). | **High** — an attacker could amplify CPU/network costs by flooding script execution. | Medium — add local file cache with version invalidation. |
| 3 | **pkgs/id** | **`WorldPolicy::file_allowed` exists but no caller invokes it** — file scope gate is unmonitored; Landlock sandbox already grants no file access beyond worker binary. | **Medium** — if a future consumer invokes it without proper admin oversight, file access control could be bypassed. | Low — add caller or document why it's intentionally disabled. |

---

## Issue IDs Reference (from recent commits)

Most-referenced open-sounding IDs: `#15793`, `#16402`, `#16503`, `#16504`, `#14428`, `#16255`, `#15639`, `#15142`, `#16366`, `#16423`

See `research-arch-context.md` for full list (60+ IDs) with title/gist derivations from commit messages.

---

## Decision Records to Review

- `doc/decisions/ID-5814-adapter-conformance-and-interop.md` — id adapter conformance
- `doc/decisions/FDR-0013-no-owner-decision-gates.md` — policy: no owner decision gates
- `pkgs/mcpx/ASSESSMENT.md` — lootbox vs mcpx assessment (schema cache, script exec, Chrome stdio)
- `pkgs/id/docs/2026-10-11T11-08-42Z_design_remaining_work/` — remaining design items (ed25519 shim, scheme v1, recent:N presets, clippy, real-network tests)
- `pkgs/id/docs/2026-10-10T04-59-57Z_feature_cross_world_access/` — cross-world write gate, force permission, file scope

---

## CI Notes

- **Zero workflows** marked `allow_failure` or `flaky` for either package.
- id-check.yml: Fast matrix checks; full flake nightly previously hit 90-min timeout (now 360 min + watchdog).
- mcpx-test.yml: Nightly sharded e2e; measured timings for optimal shard packing.
- No `allow_failure` markers found in any id/mcpx workflow.

---

*Full research document: research-arch-context.md (generated from this session)*