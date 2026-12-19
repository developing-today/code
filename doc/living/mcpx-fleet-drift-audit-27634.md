---
created: 2026-12-19
last-modified: 2026-12-19
revision: 1
---

# Bounded Drift Audit: `pkgs/mcpx` & `pkgs/fleet` CLI, Docs, and Schema Contracts (#27634)

- **Snapshot commit**: `5f5ee18475e1238597a786d404ac844640f93028`
- **Tracking**: Refs #27634 (parent epic #27623), #20785, #20792, #12459, #12460
- **Verification mode**: `statically_audited_only` (`compiled_by_producer: false`; no Go 1.27.4 or Cargo run)

## Coverage Statement

Bounded 4-item audit per #27634:

1. `pkgs/mcpx` CLI flags & subcommands vs `pkgs/mcpx/docs/cli.md` & `pkgs/mcpx/README.md`
2. `pkgs/mcpx` HTTP endpoints & worker contract vs `pkgs/mcpx/docs/http-api.md` & `pkgs/mcpx/docs/worker.md`
3. `pkgs/fleet/doc/ctx-env-contract.md` & CLI/crate flags vs `pkgs/fleet/crates/fleet-*/src/`
4. `pkgs/fleet/book/concepts/{proxy,commander,search,placement}.md` crate/symbol references vs `pkgs/fleet/Cargo.toml`

After this 4-item bounded document, the checklist in #27634 is exhausted.

---

## 1. `pkgs/mcpx` CLI Flags & Subcommands vs `docs/cli.md` & `README.md`

| ID | Doc `file:line` | Claim | Code `file:line` | Verdict | Action |
|---|---|---|---|---|---|
| `MF-CLI-01` | `pkgs/mcpx/docs/cli.md:108` | Global flags are "parsed by hand in `cmd/mcpx/main.go` before any subcommand is chosen" | `pkgs/mcpx/cmd/mcpx/main.go:20-27` delegates flag parsing to `cli.Run`; parsing lives in `pkgs/mcpx/internal/cli/run.go:129,159-215` | **drifted** | Update `cli.md:108` to cite `internal/cli/run.go`. |
| `MF-CLI-02` | `pkgs/mcpx/docs/cli.md:109-121` | Lists exactly 8 global flags (`--json`, `--tui`, `--profile`, `--skip-default`, `--all-profiles`, `--config`, `--version`/`-v`, `--help`/`-h`) as "These, and only these" | `pkgs/mcpx/internal/cli/run.go:191-199` also parses `--paths-config` (and `--paths-config=`) before dispatch; absent from `cli.md` and `pkgs/mcpx/internal/cli/root.go:904-909` | **drifted** | Add `--paths-config <path>` to `cli.md:112-121` and `root.go:904-909`. |
| `MF-CLI-03` | `pkgs/mcpx/docs/cli.md:193-199` | Prose command-group table | `pkgs/mcpx/internal/cli/dispatch.go:21-94` defines 61 `handWritten()` keys; table lists 58 and omits aliases `list` (`:24`), `namespaces` (`:25`), `logs` (`:45`) | **minor drift** | Note the 3 aliases or clarify the table lists canonical names only. |
| `MF-CLI-04` | `pkgs/mcpx/README.md` | Symlink to `docs/story.md` (3,189 lines) | `pkgs/mcpx/README.md -> docs/story.md` | **holds (note)** | Narrative entry point; readers seeking CLI reference should follow `docs/cli.md`. |
| `MF-CLI-05` | `pkgs/mcpx/docs/cli.md` backticked paths | All referenced `pkgs/mcpx/`/`internal/`/`cmd/`/`daemon/`/`docs/` paths | 0 missing paths | **holds** | Clean. |

Note: `pkgs/mcpx/docs/cli.md:62` mentions `` `mcpx serach` `` intentionally as an example of an unknown-command typo failure (not a doc typo).

---

## 2. `pkgs/mcpx` HTTP Endpoints & Worker Contract vs `docs/http-api.md` & `docs/worker.md`

| ID | Doc `file:line` | Claim | Code `file:line` | Verdict | Action |
|---|---|---|---|---|---|
| `MF-HTTP-01` | `pkgs/mcpx/docs/http-api.md:18-20` | "`internal/api/ops*.go` — 81 operations at the time of writing" | 99 `Method:` operation entries across `pkgs/mcpx/internal/api/ops*.go`: `ops.go` (58), `ops_settings.go` (12), `ops_consumer.go` (8), `ops_proto.go` (7), `ops_secrets.go` (7), `ops_exec.go` (5), `ops_resolve.go` (1), `ops_writes.go` (1) | **drifted** | Update prose snapshot or drop the fixed number in favor of `parity.md` / `GET /v1/openapi.json`. |
| `MF-HTTP-02` | `pkgs/mcpx/docs/http-api.md:90,98` | `GET /v1/health` is served on unix socket and loopback TCP | `pkgs/mcpx/internal/api/ops.go:220` and `pkgs/mcpx/internal/daemon/server.go:1054` | **holds** | Verified. |
| `MF-HTTP-03` | `pkgs/mcpx/docs/http-api.md` backticked paths | All referenced file paths | 0 missing paths | **holds** | Clean. |
| `MF-WRK-01` | `pkgs/mcpx/docs/worker.md:78-89` | 10 routes served by `worker/src/index.ts` (`/version`, `/healthz`, both `/.well-known/oauth-protected-resource*`, `/.well-known/oauth-authorization-server`, `/register`, `/authorize`, `/token`, `/mcp`, `/`) | `pkgs/mcpx/worker/src/index.ts:103-136` matches all 10 routes and 404 fallback | **holds** | Exact route match. |
| `MF-WRK-02` | `pkgs/mcpx/docs/worker.md:269-273` | Plain `[vars]` table lists 3 variables (`BRIDGE_BASE`, `ACCESS_TEAM_DOMAIN`, `ACCESS_AUD`) | `pkgs/mcpx/worker/wrangler.toml:29-38` defines 4 `[vars]`, including `VERSION = "unknown"` (`:38`, also typed in `pkgs/mcpx/worker/src/index.ts:67,82`) | **drifted** | Add `VERSION` row to the `[vars]` table at `worker.md:269-273`. |
| `MF-WRK-03` | `pkgs/mcpx/docs/worker.md` backticked paths | All referenced file paths | 0 missing paths | **holds** | Clean. |

---

## 3. `pkgs/fleet` `ctx-env-contract.md`, `orgs-registry.md`, and Crate Flags

| ID | Doc `file:line` | Claim | Code `file:line` | Verdict | Action |
|---|---|---|---|---|---|
| `MF-CTX-01` | `pkgs/fleet/doc/ctx-env-contract.md:10-34` | Defines 16 `FLEET_CTX_*` context environment variables (`FLEET_CTX_ANCESTRY`, `FLEET_CTX_GIT_HEADS`, `FLEET_CTX_HOST`, `FLEET_CTX_ID`, `FLEET_CTX_INVOCATION`, `FLEET_CTX_MESSAGE_ID`, `FLEET_CTX_MODEL`, `FLEET_CTX_MUSE_SESSION`, `FLEET_CTX_OPENCODE_PARENT`, `FLEET_CTX_OPENCODE_SESSION`, `FLEET_CTX_ORIGIN`, `FLEET_CTX_PID`, `FLEET_CTX_SCHEDULED_JOB`, `FLEET_CTX_TASK_ID`, `FLEET_CTX_TASK_NAME`, `FLEET_CTX_USER`) | `pkgs/fleet/crates/fleet-config/src/ctx.rs` non-test code contains the exact same 16 `FLEET_CTX_*` names (0 missing, 0 extra). `FLEET_CTX_SECRET_TOKEN` at `ctx.rs:398` is a negative unit-test fixture proving unknown names are dropped. | **holds** | Exact 16/16 match. |
| `MF-ORG-01` | `pkgs/fleet/doc/fleet/orgs-registry.md:1-34` | `fleet orgs list` (`--json`, `--app`, `--org`, `--permission`), `fleet orgs list --drift` (exits 0/1/69, rejects `--permission`), `fleet orgs sync` | `pkgs/fleet/crates/fleet-orgs/src/cli.rs:44,66,92,116,142-148,178-182` matches every flag and `FLEET_ORGS_TURSO_URL` | **holds** | Exact flag match. |
| `MF-DOC-01` | `pkgs/fleet/doc/{ctx-env-contract.md,fleet/orgs-registry.md,agents/remote-build-and-test.md}` | Backticked `pkgs/fleet/`, `crates/`, `doc/`, `book/` paths | 0 missing paths across all 3 docs | **holds** | Clean. |

Note: Non-`FLEET_CTX_*` environment variables (e.g., `FLEET_KV_*`, `FLEET_PKI_*`, `FLEET_PLACEMENT_*`, `FLEET_QUEUE_*`, `FLEET_OP_*`) live in domain crates outside `ctx-env-contract.md`'s stated `FLEET_CTX_*` scope and are not drift against that contract.

---

## 4. `pkgs/fleet/book/concepts/` Crate & Symbol References vs `pkgs/fleet/Cargo.toml`

| ID | Doc `file:line` | Claim | Code `file:line` | Verdict | Action |
|---|---|---|---|---|---|
| `MF-WS-01` | `pkgs/fleet/Cargo.toml:20-39` vs `pkgs/fleet/crates/` | Workspace member manifest vs directory listing | `Cargo.toml` lists **18** workspace members; `pkgs/fleet/crates/` contains **19** directories. `pkgs/fleet/crates/fleet-ca-ssh` (`Cargo.toml` declares standalone `[workspace] resolver = "2"`, `rust-version = "1.85"` vs root `1.88`) is absent from root `Cargo.toml` and unreferenced elsewhere in `pkgs/fleet/` | **drift / note** | Document `fleet-ca-ssh` as an intentionally standalone sub-workspace or add an explanatory note in `pkgs/fleet/Cargo.toml` / `architecture.md`. |
| `MF-CON-01` | `pkgs/fleet/book/concepts/{proxy,commander,search,placement}.md` | Crate names and backticked `crates/` / `pkgs/fleet/` paths | 0 unknown `fleet-*` crate references and 0 missing `crates/` / `pkgs/fleet/` paths across all 4 concept docs | **holds** | Clean. |
| `MF-CON-02` | `pkgs/fleet/book/concepts/architecture.md:14` | "The crates map: 18 crates" | `pkgs/fleet/Cargo.toml:20-39` lists 18 workspace members (consistent with member count; does not mention standalone `crates/fleet-ca-ssh`) | **holds (with note)** | Consistent with workspace members; cross-reference `MF-WS-01`. |

---

## Verification Method

Re-run read-only checks from repo root:

- `python3 scripts/docs-check/check_books.py --book fleet`
- `python3 -m unittest discover -s scripts/docs-check/tests -v`
- Verify `pkgs/mcpx/internal/cli/run.go:191-199` (`--paths-config`), `pkgs/mcpx/internal/api/ops*.go` (99 `Method:` entries), `pkgs/mcpx/worker/wrangler.toml:38` (`VERSION`), `pkgs/fleet/Cargo.toml:20-39` (18 members) vs `ls pkgs/fleet/crates/` (19 dirs).

## Change log

- r1 (2026-12-19): Initial bounded 4-item drift audit for #27634 (`5f5ee18475`).
