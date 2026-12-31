# Local D1 journal-fit PoC

From `pkgs/id/worker-poc`, run the whole smoke with:

```sh
node d1-journal-poc/smoke.mjs
```

It needs Node.js 22 or newer and `wrangler` available on `PATH`, and takes zero
CLI arguments (any supplied argument exits with status `2`). The harness
starts its own local Wrangler Worker on a free ephemeral port, gives it a
unique temporary D1 persistence directory, and stops/removes both on exit. Its
separate `wrangler.toml` is always used with `--local`; its three placeholder
database IDs (`DB`, `TENANT_A_DB`, and `TENANT_B_DB`) are not remote database
configurations. It does not use the existing Worker-PoC Wrangler config or its
Durable Object database.

The Worker (`worker.mjs`) exercises two local D1 seams:

- **Journal-fit seam (`DB` binding, `journal_entries` table):** exposes
  `GET /health`, `POST /append`, `GET /snapshot`, and `GET /tail?after=<n>`.
  It stores submitted newline-terminated JSONL bytes directly as a D1 BLOB,
  assigning a per-world ordinal with an explicit `ORDER BY ordinal ASC` when
  reading snapshots and tails. The smoke uses one synthetic world
  (`d1-journal-poc-world`) and journal header version 1 (`created` and
  `caps_granted` entries), checking that a D1 session bookmark
  (`x-d1-bookmark`) from an append is carried to a separate request and that
  snapshot bytes plus a later tail are exactly the submitted JSONL bytes.
- **Per-tenant binding-isolation seam (#15538 slice 3, `TENANT_A_DB` and
  `TENANT_B_DB` bindings, `bridge_events` and `bridge_chains` tables):**
  exposes `POST /tenant-append?tenant=a|b`,
  `GET /tenant-event?tenant=a|b&author=<hex>&seq=<n>`, and
  `GET /tenant-head?tenant=a|b&author=<hex>`. The smoke appends an event
  through tenant A's binding, reads back the event and chain head, and
  verifies that tenant B's binding returns `404` for `/tenant-event` and
  `{ next_seq: 0, head: null }` for `/tenant-head`.

## Scope and limits

- It assumes #806's single writer per world. This is an ordinal-allocation
  fit probe, not a multi-writer conflict protocol.
- #5863's storage contract is still open; this schema is only for this PoC.
- There is no signature verification implementation here. The probe checks
  exact-byte storage and ordering only.
- A D1 bookmark is a read-consistency token, distinct from the stream cursor.
  This PoC's stream cursor is only the last returned ordinal; it is not the
  proposed production ordinal-plus-digest cursor.
- D1 documents `withSession()` sequential consistency and bookmark use across
  requests as a provider contract:
  [D1 `withSession`](https://developers.cloudflare.com/d1/worker-api/d1-database/#withsession)
  and [D1 read replication](https://developers.cloudflare.com/d1/best-practices/read-replication/).
  Local Wrangler cannot prove regional replica routing, production
  `served_by_region`/`served_by_primary`, or production replica behavior.

## Schedule & CI registry alignment

- **Worker cron triggers:** none (`wrangler.toml` for `id-d1-journal-poc` declares no `[triggers]` / `crons` and binds only local `--persist-to` D1 databases `DB`, `TENANT_A_DB`, and `TENANT_B_DB`). This Worker is a local-only smoke proof of concept that is never deployed to Cloudflare, so it has no Surface 7 row in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md).

## Living Roc Host ABI Cross-Reference

Although this Worker proof of concept runs locally under Wrangler against D1 bindings and does not embed a Roc Wasm host, any downstream runtime or world-sandbox integration under `pkgs/id/` follows the living Roc host ABI contracts audited at `b8de9c52d6ae`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
