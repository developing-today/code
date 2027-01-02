# Currency, tokens and metering

ID currencies let a world, a group or a service keep score in units it defines: a game currency, a community token, a metered credit. The shipped system splits that job in two. A control plane decides what the units mean — which ledger number is which currency, who issues it, what its supply policy is. A data plane (TigerBeetle) moves the units between accounts. This chapter covers the shipped control plane, the proofs of concept that connect it to a ledger, and the metering budgets that bound how much of anything a node will accept. It also corrects, in place, a wrong address: the listing, suspension and delisting lifecycle does not live where a reader would first look for it.

## The registry: id-currency-registry

The control plane is the crate `id-currency-registry` (`crates/id-currency-registry`), built as F1 of #2062 (issue #2317), with the account factory as F2 (issue #2318). Its own statement of purpose is exact: the registry is the authority for which `u32` means what. TigerBeetle ledgers are bare non-zero `u32` values; the currency's name, symbol, scale, issuer and supply policy, and its status, live in the registry, not in the ledger.

Ledger numbers are allocated monotonically and are never recycled. Ledger 0 is never allocated. The ratified split of the number space is: `0x00000001` to `0x000FFFFF` for tenancy and system ledgers, and `0x00100000` upward for currencies (`CURRENCY_RANGE_START`). The allocator is the `Allocator` type, with `allocate` and `reserve_specific`, and its error type `AllocError`. The registry proper is `Registry`, over `CurrencyRecord`, `CurrencyStatus`, `SupplyPolicy`, `RegisterCurrency` and `RegisterAccount`, with `RegistryError`.

Persistence is a Postgres schema carried in the crate as two migration pairs: `MIGRATION_0001_UP`/`MIGRATION_0001_DOWN` for the four registry tables (`ledger_allocation`, `currency`, `currency_issuer` and `account`), and `MIGRATION_0002_UP`/`MIGRATION_0002_DOWN` for the `grant_record` table (refundable grants, with its `grant_record_live_key_hash` uniqueness index, `grant_record_user` index, and `grant_record_pending_window` sweep index). The crate ships a `Store` trait with an `InMemoryStore` that enforces the same constraints without a database, plus `PostgresStore` behind the crate's optional `postgres` feature (exposed on the root `id` crate as `currency-registry-postgres`, #10070).

The crate has five unconditional public modules (`allocator`, `factory`, `grants`, `registry` and `store`) plus a sixth module, `postgres` (re-exporting `PostgresStore`), gated behind `#[cfg(feature = "postgres")]` (off by default). It depends on nothing else in the workspace, and nothing at the facade's public surface re-exports it: the root crate's `src/currency/` modules (`gateway_poc.rs`, `gateway_service.rs`, `anchored_client.rs`, `conversion.rs` and `reconcile.rs`) name it by its crate path (`id_currency_registry::…`). A library consumer who wants the registry names the crate directly.

## The account factory

The factory (F2) creates the accounts a currency needs on a ledger cluster. Its types are `Factory` and `FactoryError`, `CurrencyAccounts`, the `AccountCluster` trait (the seam to a real cluster), `AccountSpec`, `AccountKind`, `CreateOutcome` and `ClusterError`, plus `factory::transfer_code` and the constants `PLATFORM_OWNER_ID` and `CURRENCY_RANGE_START`. Account creation is specified against the registry record: the gateway proof of concept builds an account spec from a record's ledger ID with `AccountKind::Holder`, an owner, and an empty memo string.

## What is proof of concept, and what is not shipped

Three currency artefacts exist beyond the registry crate, and all three are proofs of concept. None of them is a running currency service.

- The facade's currency modules: the root crate owns `currency` and `currency_poc` modules. The gateway proof of concept (`src/currency/gateway_poc.rs`, #2321) composes the registry with a ledger backend. The facade feature `currency-poc-tb` adds the official TigerBeetle Rust client for the #2289 live-cluster proof of concept, and `currency-registry-postgres` forwards to `id-currency-registry/postgres` for `PostgresStore` (#10070); neither feature has a CLI surface.
- The PoC harness reads one environment variable: `TIGERBEETLE_POC_BINARY` (in `src/currency_poc/harness.rs`). Unset, there is no external TigerBeetle binary. It is a harness setting, not a service configuration.
- The hosted worker carries a second gateway proof of concept (`src/currency/{gateway,ledger,relay,crypto}.ts`, #2298), described in [The hosted edition](hosted.md): an in-process ledger stub modelled on TigerBeetle, gateway-signed balance snapshots, and a UserDO relay reconciling by request-ID lookup. Its own text states it is not the permanent currency service.

One format from this family is named in the shipped tree: the currency receipt domain, `id.currency.receipt.v1`. In addition to the PoC modules above, the root crate ships library-level currency gateway and conversion modules (`src/currency/gateway_service.rs` with `IntentStore` / `GatewayIntent`, `src/currency/conversion.rs` with `ConversionSubmission` / `ConversionControl` / `LpTier`, and `src/currency/{anchored_client,anchored_root,client,fold,gateway,graph,offer,reconcile,snapshot,swap}.rs` plus `src/currency/client/convert.rs` and `src/currency/gateway_service/{anchored,convert}.rs`), though no CLI transfer, issuance or conversion command surface is exposed. The design records for the rest — ID currencies v1 (#2043) and its token extension rulings, the conversion engine with linked transfer pairs and RateAuthorisation as a signed graph object (#2063, #2290), refundable grants via pending transfers, graph-native currency contracts, and the TigerBeetle topology investigations — are carried by [Design: currency, tokens and metering](../design/currency-metering.md) (26 records in the survey's mapping).

A toy example, with invented data only: a registry operator registers a currency with symbol `EXM` (an invented example symbol) and is allocated the next free ledger number at or above `0x00100000`; the number, once allocated, is never handed to a second currency, even if the first is retired. The example is an illustration of the allocation rule, not a record of a real currency.

## Metering: the server budgets

Metering that does ship, and that every operator meets, is the `id serve` budget family in the server configuration TOML (`[budgets]`, in `crates/id-cli/src/server_config/`). Budgets bound inbound and outbound traffic per application, per peer, per world, and per IP. The defaults from `BudgetPolicy::default` in `crates/id-core/src/abuse.rs` (all nine scalar keys documented in `crates/id-cli/src/server_config/mod.rs`, resolving former disagreement WEB-14) are:

| Key                                | Default                                |
| ---------------------------------- | -------------------------------------- |
| `app_inbound_bytes_per_second`     | 32 MiB per second (33,554,432 bytes)   |
| `app_inbound_bytes_per_hour`       | 20 GiB per hour (21,474,836,480 bytes) |
| `app_outbound_bytes_per_second`    | 64 MiB per second (67,108,864 bytes)   |
| `app_outbound_bytes_per_hour`      | 40 GiB per hour (42,949,672,960 bytes) |
| `per_peer_bytes_per_hour`          | 100 MiB per hour (104,857,600 bytes)   |
| `per_peer_burst_bytes_per_minute`  | 8 MiB per minute (8,388,608 bytes)     |
| `per_world_bytes_per_hour`         | 100 MiB per hour (104,857,600 bytes)   |
| `per_world_burst_bytes_per_minute` | 8 MiB per minute (8,388,608 bytes)     |
| `per_ip_bytes_per_hour`            | 250 MiB per hour (262,144,000 bytes)   |

[Server configuration](../reference/configuration.md) is their full home. A per-counterparty override table, `[[budgets.counterparty]]` with `peer`, `bytes_per_window`, `window_seconds` and optional `messages_per_window`, replaces — it does not stack on — the per-peer limits for that peer.

World execution is metered separately, at the guest boundary: the sandbox runs guests under fuel budgets, worlds carry per-account charge configuration (`id-worlds` `account_charge`, with `WorldChargeConfig`, `WorldAccountRegistry` and `ChargeMode`), and guest burn budgets are their own module (`guest_burn`). Versioned host metering and two-level per-function metering (a burst bucket plus a hard per-tick ceiling, emitting `MeteringRecord` entries routed by function class) now ship as a library module in `crates/id-caps/src/metering_schedule.rs` (`MeteringSchedule`, `ScheduleHistory`, `Calibration`, `FunctionMeter`, `MeteringRecord`, `route`, #23061), separate from the `[budgets]` server configuration table above.

Agent actions are metered a third way, by quota: the MCP policy point charges tool calls, frames and program invocations against a grant's quota before execution, and parks the agent when the quota is exhausted. That mechanism is covered in [Agents in worlds: the MCP bridge and policy](mcp-and-agents.md).

## Listing, suspension and delisting: the corrected address

The commissioning assumption for this chapter placed the listing, suspension and delisting family in `id-directory`. The survey checked, and that is wrong: no listing, suspension or delisting record kind exists in `crates/id-directory`. The directory journal's 17 entry kinds contain none of them. The family lives in three other places:

- Signed registry lists, in `crates/id-sync/src/registry.rs`. A registry list body is canonical CBOR, signed by the registry key (Ed25519). Each entry is a `RegistryEntry`: the announcement verbatim (signed by the world key), an `included_at` time, and a `registry_seq`. A delisting is a `Tombstone{world_id, removed_at, reason, registry_seq}`, with the reason at most 200 characters. The registry's policy statement is at most 2000 characters. Unlisted worlds are refused at inclusion and skipped on import.
- The provider declaration lifecycle, in `crates/id-caps/src/declaration.rs`: `LifecycleState` runs `Filed → Admitted → Live → Suspended / Superseded / Stale → Tombstoned`. Suspension is registry state; the declared contents are unchanged. The signing domains are `id.provider-manifest.v1`, `id.provider-withdrawal.v1` and the `id.host-attested-provider:` prefix.
- Gallery listing decisions, in `crates/id-worlds/src/program_gallery_admission.rs`: admission decisions with a `ReasonClass`, and the transparency entries — removal, refusal, reinstatement — served by the web shell's gallery transparency route, with the operator's admission posture.

A fourth, narrower member of the family sits in federation: key suspension records in `crates/id-sync/src/federation/slices/b02_key_revocation.rs`, covering operator maintenance suspension, bounded or indefinite. The residency side of suspension is noted in [Residency, jurisdiction and boundaries](residency.md).

The correction matters because the three homes have three different authorities: a registry key lists and tombstones worlds, a declaration lifecycle governs providers, and a gallery operator admits and removes programs. A reader sent to `id-directory` would find none of them, and would miss that listing is a signed, sequenced, tombstone-bearing record — not a flag in a directory entry.

## Reading the currency supply audit

The report-only reconciliation job compares issuer net debits with the exact sum of holder, fee and burn balances. Lifetime posted counters are unsigned 128-bit values. The job subtracts before narrowing and keeps exact arithmetic across the complete account set. When either total or their difference exceeds the signed 128-bit report range, the currency has no numeric supply section and carries a SupplyOutsideReportRange finding with exact decimal issued, accounted and difference fields. Backend read errors retain their own finding. [Arithmetic decision and independent oracle](https://github.com/developing-today/code/issues/13542)

## Living specifications and CI contract

- Capability negotiation and metering host boundaries follow the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and the [Roc world Plaza Host ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), alongside the browser [Roc Web Wasm ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and the native `x64musl` and `arm64musl` 3-callback stdio platform ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc): `roc_init`, `roc_update`, `roc_view`).
- Scheduled checks and automation cadences are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md), with workspace verification wired in [id-check.yml](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC` plus `workflow_dispatch`, `5`–`60` minute per-job timeouts), Roc game verification in [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC` plus `workflow_dispatch`), and flat patch-series delivery governed by [patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md).
