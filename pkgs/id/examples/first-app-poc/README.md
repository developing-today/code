# First ID app — PoC: sticky notes + did-it tracker

**This is a proof of concept, not a feature.** It exists to prove the
[#2031](https://github.com/developing-today/code/issues/2031) bar before
any permanent app work is planned: two identities exchange notes and
did-it events in one shared group timeline, and one identity's did-it
view correctly excludes a third party's claims while keeping them
retrievable on demand.

**Review-round gate:** no permanent feature is built on this PoC without
a review round accepting the schema, the trust behaviour, and the open
privacy decisions recorded in the design
(`doc/2026-11-01_design_id2031.md`, "Questions for Drew"). That gate is
#2031's, and this PoC does not lift it.

## What it composes

Nothing here is a new protocol or an app-local event shape. The PoC is a
composition of library slices that landed independently:

- **Notes** are `document.put` (`DOCUMENT_KIND`) events paired with `tag.set`
  (`SET_KIND`) events in the shared group; a logical note is the `note.id` tag
  on each revision, and an edit is a new document linked by a `note.supersedes`
  tag, so concurrent heads stay visible instead of collapsing last-writer-wins
  (the PoC scenario itself uses a sequential revision from `A` to `B`). Document
  contents (`DocumentRef::for_bytes("text/markdown", ...)`) are verified via
  `verify_content` against an in-memory `BTreeMap<iroh_blobs::Hash, Vec<u8>>`
  standing in for the blob store.
- **The did-it feed** uses `didit.*` events (`ENTITY_KIND`, `EXPECTATION_KIND`,
  `RECORD_KIND` — schema + pure evaluator, #3788) in the same timeline, with
  their canonical CBOR bodies (`encode_entity_body`, `encode_expectation_body`,
  `encode_record_body`) persisted and retrievable through the generic event-body
  store (`EventStore::ingest_with_body` / `EventStore::event_body`, #4837).
- **The counted view** is the writer-set projection (`WriterSet` with
  `scope: Some("first-app-poc")` expanded via `id::idset::view::expand_set`,
  #3789): only records whose author is in the viewer's writer set (`A` and `B`)
  reach `id::didit::evaluate`. An uncounted record (`C`'s) stays stored, is
  listed with its author and `counted: false`, and its body is retrievable on
  demand.

## Where the executable artifact lives

The acceptance is an event-store integration property, so the PoC runs
as a Rust integration test rather than a Roc example (the `examples/`
Roc programs are world/capability demos; #3790's dispatch note reserves
the A/B/C test for `pkgs/id/tests/`):

```bash
nix develop ./pkgs/id --command cargo test --manifest-path pkgs/id/Cargo.toml --test first_app_poc
```

The test (`pkgs/id/tests/first_app_poc.rs`,
`test_first_app_poc_two_identities_exchange_and_a_third_partys_claims_are_excluded_but_retrievable`)
delivers all 12 signed events across 3 writers (`A`, `B`, `C`) to two
`EventStore` replicas (`store_a`, `store_b`) until their documents and tag
claims converge, then checks:

- **Notes view**: two logical notes (`note-1` titled `# Shopping list` headed by
  `B`'s superseding revision, and `note-2` titled `# C's private list` authored
  by `C`, showing that the writer set filters only the did-it view).
- **Did-it view**: three walk records listed (`A`, `B`, `C`), with `C`'s record
  uniquely marked uncounted.
- **Counted vs. control verdict**: evaluating a `CountPerPeriod { count: 3, period: Period::Day }`
  expectation (`America/Chicago`, `07:00`–`22:00`, checked at `2026-11-22 12:00`)
  over counted records yields `count == 2` (`VerdictState::Due`), whereas the
  control evaluation over all three records yields `count == 3`
  (`VerdictState::Satisfied`), proving exclusion held the view at two.
- **Restart durability**: after dropping and reopening `store_a` via
  `EventStore::open`, `store_a.event_body(&c_record_event.id)` returns `C`'s
  CBOR body byte-exact and `decode_record_body` recovers `C`'s `Record`.

## Host ABI & Platform Contract

- Runs directly as a Rust `EventStore` integration test ([`pkgs/id/tests/first_app_poc.rs`](../../tests/first_app_poc.rs), `test_first_app_poc_two_identities_exchange_and_a_third_partys_claims_are_excluded_but_retrievable`)
  rather than a guest module; invokes no `plaza_*` Wasm exports or native stdio
  callbacks.
- Distinct from the guest host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`),
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + linear `memory`, `web_abi_version() -> 1`), and
  [`../roc-stdio/README.md`](../roc-stdio/README.md) (native `x64musl` stdio),
  and omits guest capability `wants` negotiation (`plaza_wants` / `web_wants`;
  see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` (including the `first_app_poc` Rust integration test) is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
