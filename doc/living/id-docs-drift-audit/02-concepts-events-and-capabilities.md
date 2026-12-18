# ID Docs-vs-Code Drift Audit — Concepts: Events and Capabilities

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T00:53:36Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/concepts/events.md`, `pkgs/id/book/concepts/capabilities.md`
- **Total checkable behavioural/structural claims extracted**: 14
- **Verdicts**: `8` holds | `3` drifted | `3` unverifiable

## Claim Verification Matrix

| ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
| --- | --- | --- | --- | --- | --- |
| `EVC-01` | `pkgs/id/book/concepts/events.md:7` | Event store temp file is `events.redb.tmp`, format marker is `id.events.store.v9`, and `id.events.store.v8` is also accepted | `pkgs/id/crates/id-events/src/event_store/mod.rs:274,277,287 (`TEMP_NAME`, `FORMAT`, `FORMAT_V8`)` | **holds** | Exact match for all three constants. |
| `EVC-02` | `pkgs/id/book/concepts/events.md:9` | The v9 event store has 18 tables (`events` through `compacted`) | `pkgs/id/crates/id-events/src/event_store/mod.rs:291-367 (19 table definitions; includes `FIRST_RECEIPTS` / `"first_receipts"` at line 366)` | **drifted** | **fix doc**: The v9 schema now defines **19** tables; add `first_receipts` (`FIRST_RECEIPTS`, line 366). |
| `EVC-03` | `pkgs/id/book/concepts/events.md:15,17` | Wire domain tag is `id.events.v1`; `ChainExt` enforces `MAX_AFTER = 32` and `MAX_KIND_BYTES = 64` | `pkgs/id/crates/id-store/src/chain.rs:37,40,43 (`DOMAIN_TAG`, `MAX_AFTER`, `MAX_KIND_BYTES`)` | **holds** | Exact match across all three constants. |
| `EVC-04` | `pkgs/id/book/concepts/events.md:50` | Directory journal `directory.jsonl` holds `DirectoryEntry` across 17 entry kinds | `pkgs/id/crates/id-directory/src/directory.rs:147-292 (`pub enum DirectoryEntry`, 17 variants)` | **holds** | Exact match: 17 variants in `DirectoryEntry`. |
| `EVC-05` | `pkgs/id/book/concepts/events.md:52` | `id serve --world-checkpoint-every` defaults to `1000` | `pkgs/id/crates/id-cli/src/cli/mod.rs:604-605 (`#[arg(long, default_value_t = 1000, requires = "world")]`)` | **holds** | Exact match. |
| `EVC-06` | `pkgs/id/book/concepts/capabilities.md:7` | `id-caps` has 42 public modules | `pkgs/id/crates/id-caps/src/lib.rs (`pub mod` = 53)` | **drifted** | **fix doc**: Actual count is **53** (+11 beyond `capabilities.md`: `abuse_terms`, `admission_lock`, `cap_agreement`, `cap_expr`, `cap_state`, `conformance_kit`, `creation_cap`, `http_request`, `specialization`, `storage_needs`, `transport_suitability`, `world_powers`, `ws_connect` minus already-listed). |
| `EVC-07` | `pkgs/id/book/concepts/capabilities.md:36` | `CLIENT_PROVIDER_NAMESPACE = "client."` is at `world_caps.rs:312` | `pkgs/id/crates/id-caps/src/world_caps.rs:314 (`pub const CLIENT_PROVIDER_NAMESPACE: &str = "client.";`)` | **drifted** | **fix doc**: Value holds; line reference drifted from `:312` to `:314`. |
| `EVC-08` | `pkgs/id/book/concepts/capabilities.md:38` | `wants` protocol caps tick intervals at 4 distinct intervals per document | `pkgs/id/crates/id-caps/src/world_caps.rs:158-173 (`WANTS_VERSION = 1`, `MAX_WANTS_BYTES = 64*1024`, `MAX_WANTS_ENTRIES = 64`, `MAX_TICK_INTERVALS = 4`)` | **holds** | Exact match across all wants-document bounds. |
| `EVC-09` | `pkgs/id/book/concepts/capabilities.md:62` | `id serve --world-cap-policy` defaults to `deny` | `pkgs/id/crates/id-cli/src/cli/mod.rs:692 (`#[arg(long, default_value = "deny", requires = "world")]`)` | **holds** | Exact match. |
| `EVC-10` | `pkgs/id/book/concepts/capabilities.md:62` | Capability refusal error codes are `cap_denied`, `unknown_cap`, `bad_args`, `failed`, `actor_denied`, `outside_ceiling`, `result_too_large` | `pkgs/id/crates/id-caps/src/world_caps.rs:999-1151 (`denied`, `unknown`, `bad_args`, `failed`, `actor_denied`, `outside_ceiling`, `result_too_large`)` | **holds** | Exact match for all 7 refusal constructors. |
| `EVC-11` | `pkgs/id/book/concepts/capabilities.md:58` | `id-config` rejects ceiling widening with `CeilingWidened` | `pkgs/id/crates/id-config/src/lib.rs:645 (`ConfigError` enum)` | **holds** | Verified: `id-config` enforces narrowing-only ceilings in `ConfigError`. |
| `EVC-12` | `pkgs/id/book/concepts/capabilities.md:48` | Marks world-cap grant record format as **unverified** against survey sources | `pkgs/id/crates/id-caps/src/world_caps.rs:1660 (`granted(&self) -> &BTreeSet<String>`)` | **unverifiable** | Doc explicitly flags grant record persistence format as unverified; live runtime stores active grant set as `BTreeSet<String>` in `world_caps.rs:1660`. |
| `EVC-13` | `pkgs/id/book/concepts/capabilities.md:76` | Marks whether a single named host-side policy type equivalent to `PolicySession` exists as **unverified** | `pkgs/id/crates/id-caps/src/mcp_policy.rs (`PolicySession`)` | **unverifiable** | Explicitly marked unverified in doc; host enforcement is distributed across `id-worlds` world runtime and `id-caps::world_caps`. |
| `EVC-14` | `pkgs/id/book/concepts/capabilities.md:80` | Marks presence of `speech.*` conversational audio capabilities in shipped catalog as **unverified** | `pkgs/id/crates/id-caps/src/world_caps.rs:446 (`PROVIDER_REGISTRY`)` | **unverifiable** | Explicitly marked unverified/design-only in doc; no `speech.*` provider is registered in static `PROVIDER_REGISTRY`. |

## Re-runnable Verification Method

```bash
# Verify events.redb format markers and table count
grep -nE 'id\.events\.store\.v|TableDefinition::new|MultimapTableDefinition::new' pkgs/id/crates/id-events/src/event_store/mod.rs
# Verify ChainExt constants and id-caps pub mod count
grep -nE 'DOMAIN_TAG|MAX_AFTER|MAX_KIND_BYTES' pkgs/id/crates/id-store/src/chain.rs
grep -cE '^\s*pub\s+mod\s+' pkgs/id/crates/id-caps/src/lib.rs
grep -n 'CLIENT_PROVIDER_NAMESPACE' pkgs/id/crates/id-caps/src/world_caps.rs
```

## Notes

- Three items explicitly marked `unverified` in `capabilities.md` are recorded as `unverifiable` so future audits can resolve them once design/persistence records stabilize.
- Confirmed drifts: `events.redb` grew from 18 to 19 tables (`first_receipts`), `id-caps` grew from 42 to 53 `pub mod` items, and `CLIENT_PROVIDER_NAMESPACE` shifted to line 314.
