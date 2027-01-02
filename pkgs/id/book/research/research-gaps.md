# Gap areas: versioning, governance, abuse, accessibility, discovery, backup, deprecation

_Track I of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `1888a09f75`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is an inference rather than a reading, it says so._

## The answer first

Track I is the gap pass: the seven areas the other tracks assume but none owns. The pattern is the same in almost every area — **the mechanism exists at the bottom of the stack and the policy surface at the top is missing.**

- **Versioning/migration is the strongest area.** The app-upgrade path already probes a migration on a copied snapshot and commits only after an exact round-trip ([lifecycle](lifecycle.md)). What is missing is a _journal-format_ version policy: Track G found the capture format spans one world only, and no rule says which journal versions a new host must still replay.
- **Identity governance is decided, not yet surfaced.** Recovery codes, guardian quorums and device revocation are specified in the directory crate and the lifecycle record. No account surface shows a participant which recovery paths genuinely exist for their identity (the lifecycle record itself flags this).
- **Abuse is the emptiest area.** There is a `deprecated` flag in capability declarations and grant/revocation machinery, but no rate, quota, report, or block concept anywhere in the ID crates surveyed for this chapter. Every prior federated system that skipped this (Usenet, early ActivityPub) paid for it later; the capability model gives ID a cheaper place to put it than any of them had — at the grant, not at the content.
- **Accessibility has a real foundation and no conformance gate.** The native lowering builds a semantic tree with role/name from declared UI, and the clients record specifies focus-preservation fixtures. Nothing runs those fixtures as a release gate, and the web shell has no equivalent stated check.
- **Discovery exists for readers, not for worlds.** The discovery-search chapter covers finding content in the graph; there is no world/app directory contract — how a participant finds a world they are not already a member of, and what a listing may disclose about a private world.
- **Backup is specified for identity keys and unspecified for world state.** Backup v1 wraps the identity key with signed upload epochs and deletion replay protection. A world's journal is its capture format (Track G), but no backup cadence, retention, or restore-drill contract exists for worlds or apps.
- **Deprecation has exactly one flag.** `id-caps` declarations carry `deprecated: bool` ("still invocable, shown as deprecated in discovery", D4). There is no deprecation _process_: no notice period, no usage telemetry gate, no removal version, for capabilities, schemas, transports, or app versions.

> **Status update (2026-12-27, `main` at `0be9176594cd`):** Several gaps catalogued at `1888a09f75` now have landed crate contracts in `pkgs/id/`:
>
> - **Journal-format versioning (`IDEA-0506`, `#18850`):** `pkgs/id/crates/id-worlds/src/release_manifest.rs` declares the journal-format support window derived from `JOURNAL_VERSION` and `MAX_JOURNAL_VERSION`, alongside `check_journal_version` and deprecation floor checks.
> - **Abuse terms & resource quotas (`IDEA-0510`, `#18853`; `IDEA-0639`, `IDEA-0046`, `#15577`):** `pkgs/id/crates/id-caps/src/abuse_terms.rs` defines typed, validated `AbuseTerms` (`DEFAULT_CHAT_BURST = 50`, `AbuseTerms::default`, converting to `id_core::abuse::AbusePolicy`) carried on `JoinGrant`, while `pkgs/id/crates/id-caps/src/quota_cap/mod.rs` adds six-vector attenuatable Jini-leased `QuotaCapToken` (`ResourceVector`: `compute_fuel`, `memory_bytes`, `storage_bytes`, `ingress_bandwidth_bps`, `egress_bandwidth_bps`, `concurrent_slots`) and exact-rational `DrfScheduler` (`ExactShare`, `LocalLeaseWindow`).
> - **World governance capability bits (`IDEA-0477`, `IDEA-0509`, `#18842`):** `pkgs/id/crates/id-caps/src/governance.rs` defines `GovernanceScopes` (eight actions: `flag`, `hide`, `close-report`, `decide-appeal`, `revoke`, `admit`, `expel`, `succeed` plus `DELEGATE`, with `GovernanceScopes::attenuate` and `GovernanceScopes::implied` never implying `SUCCEED`).
> - **Whole-node backup & compaction (`IDEA-0647`, `IDEA-0185`, `IDEA-0628`, `#22035`):** `pkgs/id/crates/id-store/src/node_backup/mod.rs` implements streaming `IDBUNDLE/2` online backups (`create_node_backup`, `restore_node_backup`, `verify_node_backup`, `verify_node_backup_with_bagit`, `compact_redb_file`, `compact_node_redb_stores`) with fail-closed staging restore and `no_auto_pin: true` sovereignty.
> - **Still open:** live runtime enforcement wiring for non-default `AbuseTerms`, audience, and admission-cost consumers; accessibility conformance release gates; a public world/app directory contract; and a multi-surface deprecation process beyond journal floors.

## 1. Versioning and migration

**What exists.** Signed program bundles bind author identity, fork lineage, manifest and payload, verifiable offline. The upgrade code copies current state, runs the migration probe, encodes and reads back, and commits only after exact round-trip verification; it reads legacy v1 snapshots and writes v2, and a failed or oversize migration leaves the former program and snapshot intact ([lifecycle](lifecycle.md), "App distribution, migration and rollback"). Namespaces carry a schema version in their derived-namespace record, and resolution is generation-checked with an audit entry per mutation.

**The gaps.**

- **Journal format versioning.** Replay is ID's core promise (Track G: a world replays from module hash, seed and journal). No journal header version, no list of journal versions a host must accept, and no migration story for a journal written by a newer host opened on an older one. This is the single highest-risk gap in this chapter: it is invisible until the first incompatible journal ships.
- **Schema evolution for graph data.** Namespace schema versions exist, but there is no rule for what a reader does with an unknown schema version — the provenance chapter's "preserve an unknown handler reference and its original bytes" is a proposal, not a contract.
- **Downgrade policy.** The lifecycle record states it plainly: a post-commit downgrade needs a compatible reverse migration or a retained checkpoint; a blind pointer change can strand new data. No retained-checkpoint policy exists yet.

**Prior art.** TUF's stale-metadata and rollback protections are already cited by the lifecycle record for release ordering; the same discipline (signed, monotonically ordered metadata; refuse silent rollback) applies to journal-format versions. SQLite's file-format promise — every version reads every older file — is the standard a replay-based system should state explicitly, even if ID chooses a bounded window instead.

**Steal:** an explicit journal-format support window, stated in the release manifest next to the ABI/schema ranges the releases chapter already proposes. **Avoid:** silent best-effort replay of unknown journal versions.

## 2. Identity governance

**What exists.** Keyset events cover device enrollment and revocation, admin rotation, identity-provider bindings and checkpoints; authorization depends on chain position. Recovery codes (#5888 v1.2: ten one-use 100-bit codes, cancellable 72-hour claim) and guardian successor requests with threshold approvals and Rule R are specified and partly implemented in the directory crate, with a CLI flow ([lifecycle](lifecycle.md)).

**The gaps.**

- **No governance surface.** No client shows: which recovery paths are enrolled, when a device was last seen, which guardians are configured, or what happens on loss. The lifecycle record's own migration note — a preexisting identity may have zero enrolled recovery paths and its account page should say so honestly — is unimplemented as a surface.
- **No governance for worlds.** Who may admit, expel, or succeed a world operator is not a designed capability surface; Track A (history) found the same gap from the other direction — governance is the recurring historical failure (LambdaMOO wizards, Habitat operators).
- **No dispute record.** A contested revocation or guardian action has no evidence format, though the keyset chain already produces exactly the signed history one would need.

**Prior art.** NIST SP 800-63B treats recovery codes and recovery contacts as distinct methods (already cited in the lifecycle record). Keybase's and Signal's device-list surfaces are the usability bar: governance that a participant cannot inspect does not exist for them.

**Steal:** one account surface that renders the keyset chain as answers — who can sign, who can deny, who can help after loss (the #5884 ceremony questions). **Avoid:** admin tooling that bypasses the chain; every governance action should be a chain event or it did not happen.

## 3. Abuse

**What exists.** Grants, revocation, capability ceilings, and per-provider enforcement at invocation. Federation and messaging chapters discuss contacting members and contesting a result. Nothing else: this chapter's survey of the ID crates and research corpus found no rate limit, quota, report, block, or spam concept for worlds, apps, or messages. (Inference: absence from the surveyed corpus, not proof of absence from every design doc.)

**The gaps.**

- **No admission cost.** Creating identities, worlds, or grant requests is free and unbounded as far as any surveyed contract states — the precondition for spam and Sybil pressure the moment a public world exists.
- **No report/block path.** A participant who receives abuse through a portal or message has no in-protocol action; contesting a _result_ is designed, contesting _conduct_ is not.
- **No operator tooling contract.** World operators will moderate whether or not ID designs it (Track A's historical finding). Undesigned moderation becomes host-level file deletion — unaccountable and unreplayable.

**Prior art.** ActivityPub's history is the cautionary tale: blocking and reporting were retrofitted per-implementation and interop suffered for years. Email's lesson is the opposite shape: put the cost at admission and transport (authentication, rate), not at content inspection. ID's capability model allows a third shape neither had: abuse controls as _capabilities and grant terms_ — rate and audience as grant fields, revocation already exists.

**Steal:** report/block/admission-cost as grant-level and chain-level records, designed before the first public world. **Avoid:** content-scanning as the primary defence; it does not compose with encrypted or offline worlds.

## 4. Accessibility

**What exists.** The id-render native lowering constructs an accessibility role/name and a semantic tree from declared UI. The clients record ([research-clients](research-clients.md)) specifies the hard parts properly: focus preserved by logical control identity across view refreshes, a screen-reader-friendly object index for large boards, announcements once per accepted operation, and acceptance fixtures (focus B survives an insert before A; a stale pointer sequence admits zero actions). It cites the W3C ARIA keyboard practices and Android Compose semantics, including the merged/unmerged tree distinction.

**The gaps.**

- **No conformance gate.** The fixtures are specified; nothing in the surveyed release material runs them as a gate, and the releases chapter's per-platform oracles mention assistive navigation only for Android.
- **Web shell parity is unstated.** The native lowering has a semantic tree; no equivalent statement exists for the web shell's DOM output.
- **No accessibility statement per app.** The capability catalogue discloses what an app may do; nothing discloses what an app _requires_ — input modality, timing pressure, colour dependence — before a participant joins.

**Prior art.** WCAG 2.2 is the floor, not the target; the clients record's fixture style (state-based, renderer-independent) is stronger than checklist conformance and should be kept. Game accessibility practice (e.g. remappable input, no timing-only interactions) maps directly onto world apps.

**Steal:** promote the existing fixtures to a release gate shared by shells, and add an app accessibility declaration beside the capability declaration. **Avoid:** screenshot-diff "accessibility testing"; the clients record already explains why a renderer grading itself is no oracle.

## 5. Discovery

**What exists.** Discovery of _content_: the discovery-search chapter covers what a reader can find in the ID graph, and the messaging chapter covers discovering a world you are then contacting. Capability declarations are "shown as deprecated in discovery" (D4), which implies a capability discovery surface exists in design.

**The gaps.**

- **No world/app directory contract.** How a world or app becomes findable, what a listing contains, who may list it, and how listing interacts with the gallery's operator policy are undesigned. The gallery applies operator policy for installation; discovery is upstream of installation and has no equivalent.
- **No privacy rule for listings.** A listing that leaks a private world's membership, activity, or existence is a disclosure bug the graph model makes easy to commit by accident (inference from the provenance chapter's disclosure discussions).
- **No ranking/manipulation stance.** Any directory that orders results will be gamed; the abuse section's admission-cost point applies to listings too.

**Prior art.** App stores centralise this and become gatekeepers — ID's gallery design already rejects a central catalog for installation, so discovery should be _a capability over signed listings_, not a place. Early web directories and DNS both show the value of boring, signed, cacheable listing records.

**Steal:** signed, content-addressed listing records that any host may mirror and any client may filter. **Avoid:** a single blessed directory; it recreates the catalog the gallery design refused.

## 6. Backup

**What exists.** Identity backup is genuinely designed: Backup v1 wraps the identity key client-side, enforces increasing signed upload epochs, retains deletion replay protection, and binds restore confirmations to backup generation and restore epoch, with a stale-confirmation fixture ([lifecycle](lifecycle.md)). Separately, a world's journal is already a capture format for that world (Track G).

**The gaps.**

- **No world-state backup contract.** Cadence, retention, encryption custody, and — most importantly — the restore drill are unspecified for worlds and apps. A journal that has never been restored onto a fresh host is a hope, not a backup.
- **No cross-app capture.** Track G: the capture format spans one world; a participant's state spans many apps.
- **No deletion semantics for backups.** Identity backup has deletion replay protection; world backup has no stated answer to "delete my world everywhere, including backups."

**Prior art.** The 3-2-1 rule is table stakes; the transferable lesson is from database practice — a backup is only the restore you have rehearsed. Tarsnap's and restic's content-addressed, client-encrypted shapes match ID's journal and custody model closely.

**Steal:** restore drills as the acceptance test (restore a world from backup onto a clean host, replay, compare head), and per-participant encrypted, content-addressed journal archives. **Avoid:** host-side plaintext world backups; they silently defeat the custody variants the identity design worked to preserve.

## 7. Deprecation

**What exists.** One flag: capability declarations in `crates/id-caps/src/declaration.rs` carry `deprecated: bool` — "still invocable, shown as deprecated in discovery (D4)" — serialised into the declaration's canonical form. The releases chapter proposes a release manifest recording ABI/schema ranges and previous-release requirements.

**The gaps.**

- **No process around the flag.** Nothing states who may deprecate, what notice consumers get, whether usage is measured before removal, or in which version a deprecated capability, schema, transport, or app version is actually removed.
- **No deprecation for the other surfaces.** Schemas, journal formats (§1), transports (Track E's asymmetric paths will age), and purity levels (Track G) have no deprecation concept at all.
- **No consumer-side surfacing.** A world built on a deprecated capability gets no stated warning at authoring, grant, or run time — only the discovery display.

**Prior art.** Rust's own deprecation discipline (attribute, lint, editions for breaking change) and Kubernetes' deprecation policy (announced periods tied to release counts, removal only after the period, API-usage telemetry via audit) are the two proven shapes; both share the rule ID should adopt: **deprecation is a schedule with a removal version, not a boolean.**

**Steal:** extend the declaration with `deprecated_since` and `removed_in` (or an equivalent schedule record), and require the same three fields for schema and journal-format versions. **Avoid:** flag-only deprecation that never removes anything — it trains consumers to ignore the flag.

## Candidate items from this track

Recorded in the idea inventory as IDEA-0506–IDEA-0513 (renumbered twice on rebase from IDEA-0484–IDEA-0491: Track F landed 0484–0491 first, then Track C landed 0500–0505; appended and sequential):

1. Journal-format support window stated in the release manifest, with refuse-silent-rollback semantics (§1).
2. Unknown-schema-version reader contract: preserve bytes, surface unresolved, retry after upgrade (§1).
3. Account governance surface rendering the keyset chain as the three #5884 answers (§2).
4. World governance as a capability surface: admit/expel/succeed as chain events (§2).
5. Abuse controls at the grant: admission cost, rate and audience as grant terms; report/block as chain records (§3).
6. Accessibility fixtures promoted to a cross-shell release gate, plus a per-app accessibility declaration (§4).
7. Signed, content-addressed world/app listing records with a private-world non-disclosure rule (§5).
8. World backup contract: encrypted journal archives with a rehearsed restore drill as the acceptance test, and deletion semantics (§6). The deprecation schedule (§7) is folded into item 1's manifest work and the declaration extension is small enough to ride with it.

## What this track did not do

No code was written and no fixture was run; every "what exists" claim above is a reading of the cited chapters and the `id-caps` declaration source at the stated revision. Candidate issues are noted, not filed — Phase 2 aggregation owns deduped filing against the inventory IDs.

## Host ABI & Capability Boundary

Versioning, deprecation, and capability governance gaps tracked here operate against three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (12 required + 2 optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Scheduled CI & fleet registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, 5–60 min per-job timeouts), and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
