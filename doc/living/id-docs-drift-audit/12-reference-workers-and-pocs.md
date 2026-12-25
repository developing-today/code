# ID Docs Drift Audit — Reference: Hosted Worker, Mail Worker & Worker POCs (Slice 12)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T03:58:47Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/reference/hosted-worker.md`, `pkgs/id/book/reference/mail-worker.md`, `pkgs/id/book/reference/worker-poc.md`, `pkgs/id/book/reference/d1-journal-poc.md`
- **Total checkable behavioural/structural claims extracted**: 7
- **Verdicts**: `4` holds | `2` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                                 | Claim summary                                                                                                              | Code `file:line` (symbol)                                                                                                                                        | Verdict          | Disposition / Notes                                                                                                                                                                               |
| -------- | --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `WRK-01` | `pkgs/id/book/reference/hosted-worker.md:14,58`                 | `hosted-worker/wrangler.toml` declares local-only Worker `id-hosted-worker`, `compatibility_date = "2025-06-01"`           | `pkgs/id/hosted-worker/wrangler.toml:1-7`                                                                                                                        | **holds**        | Exact match on header, name, and compatibility date.                                                                                                                                              |
| `WRK-02` | `pkgs/id/book/reference/hosted-worker.md:91`                    | `UserDO` SQLite schema is `SCHEMA_VERSION = 3` with tables `meta`, `kv`, `blobs`, plus bridge schema                       | `pkgs/id/hosted-worker/src/user-do.ts:131,399-423 (`SCHEMA_VERSION = 3`, `bridge_ws_sessions`)`                                                                  | **drifted**      | **fix doc**: `SCHEMA_VERSION = 3` holds, but `user-do.ts:423` also creates `bridge_ws_sessions`, omitted from the doc table list.                                                                 |
| `WRK-03` | `pkgs/id/book/reference/mail-worker.md:11,91`                   | Mail Worker uses `compatibilityDate = 2026-10-01` in `config.json` and 4 bindings in `cloudflare.config.ts` / `deploy.mjs` | `N/A (no `mail-worker`source tree in`developing-today/code`)`                                                                                                    | **unverifiable** | External infrastructure repo not present in `developing-today/code`; cannot verify statically in this checkout.                                                                                   |
| `WRK-04` | `pkgs/id/book/reference/worker-poc.md:9-10,35`                  | `pkgs/id/worker-poc/` defines Worker `id-worker-poc` (`src/worker.ts`) binding Durable Object `WORLD` (`WorldObject`)      | `pkgs/id/worker-poc/wrangler.toml:1,12-14`                                                                                                                       | **holds**        | Exact match: `name = "id-worker-poc"`, `name = "WORLD"`, `class_name = "WorldObject"`.                                                                                                            |
| `WRK-05` | `pkgs/id/book/reference/worker-poc.md:76; hosted-worker.md:219` | `worker-poc/src/manifest.ts` refuses `portability=native` and memory above 64 MB                                           | `pkgs/id/worker-poc/src/manifest.ts:6,15-20 (`HOSTED_MEMORY_CEILING_BYTES`)`                                                                                     | **holds**        | Exact match: `64 * 1024 * 1024` ceiling and `portability === "native"` rejection.                                                                                                                 |
| `WRK-06` | `pkgs/id/book/reference/d1-journal-poc.md:9-12,41`              | `id-d1-journal-poc` binds D1 `DB` (`00000000-0000-0000-0000-000000000001`) with `WORLD_ID = "d1-journal-poc-world"`        | `pkgs/id/worker-poc/d1-journal-poc/wrangler.toml:1,11-13; `worker.mjs:1``                                                                                        | **holds**        | Exact match on Worker name, primary `DB` binding, placeholder ID, and `WORLD_ID`.                                                                                                                 |
| `WRK-07` | `pkgs/id/book/reference/d1-journal-poc.md:35-41,47-52`          | Claims "One binding, from `wrangler.toml`: `DB`" and only 4 routes (`/health`, `/append`, `/snapshot`, `/tail`)            | `pkgs/id/worker-poc/d1-journal-poc/wrangler.toml:11-23 (`TENANT_A_DB`, `TENANT_B_DB`); `worker.mjs:254-290` (`/tenant-append`, `/tenant-event`, `/tenant-head`)` | **drifted**      | **fix doc**: `wrangler.toml` now declares **3** D1 bindings (`DB`, `TENANT_A_DB`, `TENANT_B_DB`) and `worker.mjs` serves **7** routes (adding `/tenant-append`, `/tenant-event`, `/tenant-head`). |

## Re-runnable Verification Method

```bash
cat pkgs/id/worker-poc/wrangler.toml
cat pkgs/id/worker-poc/d1-journal-poc/wrangler.toml
grep -n 'url.pathname ===' pkgs/id/worker-poc/d1-journal-poc/worker.mjs
grep -n 'CREATE TABLE' pkgs/id/hosted-worker/src/user-do.ts
```

## Notes

- Completes 100% of `pkgs/id/book/reference/` (20/20 chapters across batches b2 + b3).
- Confirmed drifts: `d1-journal-poc.md` still states 1 D1 binding (`DB`) and 4 routes, whereas code now defines 3 bindings (`DB`, `TENANT_A_DB`, `TENANT_B_DB`) and 7 routes; `hosted-worker.md:91` omits `bridge_ws_sessions`. `mail-worker.md` targets an external repo (`unverifiable`).
| ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
| --- | --- | --- | --- | --- | --- |
| `WRK-01` | `pkgs/id/book/reference/hosted-worker.md:14,58` | `hosted-worker/wrangler.toml` declares local-only Worker `id-hosted-worker`, `compatibility_date = "2025-06-01"` | `pkgs/id/hosted-worker/wrangler.toml:1-7` | **holds** | Exact match on header, name, and compatibility date. |
| `WRK-02` | `pkgs/id/book/reference/hosted-worker.md:91` | `UserDO` SQLite schema is `SCHEMA_VERSION = 3` with tables `meta`, `kv`, `blobs`, plus bridge schema | `pkgs/id/hosted-worker/src/user-do.ts:131,399-423 (`SCHEMA_VERSION = 3`, `bridge_ws_sessions`)` | **drifted** | **fix doc**: `SCHEMA_VERSION = 3` holds, but `user-do.ts:423` also creates `bridge_ws_sessions`, omitted from the doc table list. |
| `WRK-03` | `pkgs/id/book/reference/mail-worker.md:11,91` | Mail Worker uses `compatibilityDate = 2026-10-01` in `config.json` and 4 bindings in `cloudflare.config.ts` / `deploy.mjs` | `N/A (no `mail-worker` source tree in `developing-today/code`)` | **unverifiable** | External infrastructure repo not present in `developing-today/code`; cannot verify statically in this checkout. |
| `WRK-04` | `pkgs/id/book/reference/worker-poc.md:9-10,35` | `pkgs/id/worker-poc/` defines Worker `id-worker-poc` (`src/worker.ts`) binding Durable Object `WORLD` (`WorldObject`) | `pkgs/id/worker-poc/wrangler.toml:1,12-14` | **holds** | Exact match: `name = "id-worker-poc"`, `name = "WORLD"`, `class_name = "WorldObject"`. |
| `WRK-05` | `pkgs/id/book/reference/worker-poc.md:76; hosted-worker.md:219` | `worker-poc/src/manifest.ts` refuses `portability=native` and memory above 64 MB | `pkgs/id/worker-poc/src/manifest.ts:6,15-20 (`HOSTED_MEMORY_CEILING_BYTES`)` | **holds** | Exact match: `64 * 1024 * 1024` ceiling and `portability === "native"` rejection. |
| `WRK-06` | `pkgs/id/book/reference/d1-journal-poc.md:9-12,41` | `id-d1-journal-poc` binds D1 `DB` (`00000000-0000-0000-0000-000000000001`) with `WORLD_ID = "d1-journal-poc-world"` | `pkgs/id/worker-poc/d1-journal-poc/wrangler.toml:1,11-13; `worker.mjs:1`` | **holds** | Exact match on Worker name, primary `DB` binding, placeholder ID, and `WORLD_ID`. |
| `WRK-07` | `pkgs/id/book/reference/d1-journal-poc.md:35-41,47-52` | Claims "One binding, from `wrangler.toml`: `DB`" and only 4 routes (`/health`, `/append`, `/snapshot`, `/tail`) | `pkgs/id/worker-poc/d1-journal-poc/wrangler.toml:11-23 (`TENANT_A_DB`, `TENANT_B_DB`); `worker.mjs:254-290` (`/tenant-append`, `/tenant-event`, `/tenant-head`)` | **drifted** | **fix doc**: `wrangler.toml` now declares **3** D1 bindings (`DB`, `TENANT_A_DB`, `TENANT_B_DB`) and `worker.mjs` serves **7** routes (adding `/tenant-append`, `/tenant-event`, `/tenant-head`). |
