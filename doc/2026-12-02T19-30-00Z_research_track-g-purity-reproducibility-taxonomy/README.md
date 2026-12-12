# Track G: Purity, Reproducibility, and the 6-Level Capability Taxonomy of Apps

- **Research Track:** Phase 1 — Track G (`PROMPT.md` §Phase 1 Track G)
- **Target Repository Path:** `doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md`
- **Issue Reference:** `Refs #18437`
- **Primary Inventory Anchor:** `IDEA-0451` (building on `IDEA-0001`, `IDEA-0006`, `IDEA-0010`, `IDEA-0016`, `IDEA-0080`, `IDEA-0298`, `IDEA-0310`, `IDEA-0446`, `IDEA-0447`, `IDEA-0449`, `IDEA-0450`, `IDEA-0455`, `IDEA-0456`)
- **Pinned `developing-today/code` `main` SHA Inspected:** `0625e277cef41951ba1d3726fc46472178cf781f` (`2026-12-02`)
- **Related ID Book Chapters Built Upon:** `pkgs/id/book/research/roc.md`, `research-catalogue.md`, `research-developer.md`, `research-authority.md`, `research-provenance.md`, `research-contracts.md`, `lifecycle.md`, `scale.md`, `research-idea-inventory.md`
- **Epistemic Hygiene:** Every codebase reference cites exact verified paths and line numbers at `0625e277`; every external specification cites fetched primary docs/repos or explicitly labeled `[Bibliographic reference; full text not fetched on VM]`; every unmeasured projection is explicitly tagged **`[Speculation]`**.

---

## Executive Summary

ID's capability spine already enforces a binary structural purity distinction in `pkgs/id/crates/id-caps`: every production capability provider (`56` host entries in `world_caps/catalog.rs` + `2` client entries in `world_caps/client.rs` = `58` total) is classified in `world_caps/purity.rs` as either `PurityClass::Pure` or `PurityClass::Impure(ImpurityKind)`, and `composition_purity.rs` already separates opaque slot containment (`CompositionMode::Embed`, $A \triangleright B$) from direct communication/library integration (`CompositionMode::Integrate`, $A \bowtie B$). However, binary purity (`pure` vs. `impure`) collapses radically different reproducibility and risk regimes—a Nix-like deterministic transformer reading pinned content-addressed blobs, a journal-reproducible chess match, a graph-contained IRC room, an allowlisted weather fetcher, and an unrestricted external agent all collapse into one undifferentiated `"impure"` bucket.

This document establishes the formal **6-Level Purity & Reproducibility Taxonomy** (`IDEA-0451`) and resolves five concrete engineering questions:

1. **Formal 6-Level Lattice with Fail-Closed Top ($\top$):** We define exact operational contracts, manifest schemas, capability partitions, static/runtime admission checks, and fail-closed violation rules for **`L1 Pure`**, **`L2 ReproducibleWithDeps`**, **`L3 JournalPure`**, **`L4 GraphContained`**, **`L5 FetchImpure`**, and **`L6 GathererPipeline`**, topped by a fail-closed **`UnscopedImpure` ($\top$)** element for uncertified dynamic capability usage (`<unknown>`), wildcards (`"*"`), or unscoped external I/O/MCP (`#10405` §10). Crucially, we show why **`L6 GathererPipeline`** is structurally a two-tier architecture: its outer gatherer shell holds open-world gathering authority while every compute phase is strictly a certified `L1` or `L2` kernel invoked across a frozen content-addressed **Phase Capture Boundary**, yielding stronger auditability and offline replayability than an unstructured `L5` monolith.
2. **Verified Wasmtime Determinism Gap in `sandbox.rs`:** Direct inspection of `pkgs/id/crates/id-worlds/src/sandbox.rs:153-167` (pinning `wasmtime = "=49.0.7"` in `id-worlds/Cargo.toml:100`) confirms that `sandbox_engine()` enables `consume_fuel(true)` and non-trapping `epoch_interruption(true)` and rejects all Wasm imports (`sandbox.rs:524`), **but does NOT enable** `cranelift_nan_canonicalization(true)`, `relaxed_simd_deterministic(true)` / `wasm_relaxed_simd(false)`, `memory_init_cow(false)`, or deterministic memory growth. Because Wasmtime defaults both `cranelift_nan_canonicalization` and `relaxed_simd_deterministic` to `false`, bit-identical `L1`/`L2`/`L3` outputs across x86-64 and ARM64 hosts are **not yet guaranteed** for floating-point or SIMD guests (`IDEA-0298`).
3. **Phase Capture & Deterministic Replay Format (`ID-PCAP-v1`):** We specify a canonical, duplicate-key-refusing, BLAKE3 Merkle-committed capture and receipt format binding `IDEA-0016` / `b19_signed_receipt.rs` Ed25519 receipts, separating **Gatherer Witness Signatures** from independently reconstructible **Compute Verifier Claims** (`IDEA-0006`), enforcing pre-capture credential stripping and B18 scoped-replayable encryption, and providing an exact zero-network offline replay verification algorithm.
4. **Formal Proof & Refinement of World Composition (`Embed` vs. `Integrate`):** Answering `PROMPT.md` §Track G's challenge (_"the world's level is presumably the maximum — prove or refine"_), we prove **Theorem 1** (under `Integrate` $A \bowtie B$, effective purity **must** equal the lattice join $\Pi(A) \sqcup \Pi(B) = (\max(L_A, L_B), E_A \cup E_B, C_A \wedge C_B)$, escalating to $\top$ on unscoped cross-world access) and **Theorem 2** (under `Embed` $A \triangleright B$, naive $\max(L_A, L_B)$ is **too coarse**—falsely destroying `layout`'s non-interference confinement—while naive unconditional isolation is **unsound** under four exact breach conditions: shared writable channels, Tier 1–3 layout introspection escalation, cross-slot payload proxying, and unisolated resource/timing contention). We therefore replace single-scalar world purity with the **Dual-Vector World Purity Contract** $\vec{\Pi}(W) = (\Pi_{\text{self}}(W),\ \Pi_{\text{envelope}}(W))$ and specify a 100% backward-compatible migration path for `id-caps`.
5. **Content-ID Memoization, Reuse/Remix/Transpose, and Heavy-Use + Local-First P2P:** Extending shipped `pkgs/id/crates/id-worlds/src/world_cache.rs`, we define domain-separated BLAKE3 runtime memoization keys for all 6 levels—strictly improving on Bazel REAPI v2's timeout-in-key design via deterministic `fuel_spent <= caller_fuel_limit` checks—paired with zero-trust verification (`AlwaysReconstruct`, `TrustedBuilderWithSpotCheck`, `QuorumKofN`), formal Embed/Reuse/Remix/Transpose transitions, and a unified scale architecture spanning a single laptop inviting a friend by iroh ticket (zero central servers) up to multi-TB hub caches serving thousands of concurrent users via singleflight deduplication.

---

## 1. Codebase Ground Truth & Prior Art Foundations

### 1.1 Landed Purity, Capability, Determinism, and Caching Primitives on `main` (`0625e277`)

Before introducing new mechanisms, we audit the exact mechanisms already shipped in `developing-today/code` at `0625e277`:

| Landed Subsystem                           | Exact Repo Path & Lines                                                                                                                    | What Is Shipped Today                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Track G Gap / Refinement Needed                                                                                                                                                                                                                                               |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Binary Structural Purity**               | `pkgs/id/crates/id-caps/src/world_caps/purity.rs:19-153`                                                                                   | `PurityClass::{Pure, Impure(ImpurityKind)}` (`Nondeterministic`, `AmbientRead`, `StateWrite`, `ExternalIo`, `CrossAppBridge`, `Unknown`); exhaustive 58-of-58 mapping of all 56 `PRODUCTION_CATALOG_ENTRIES` (`catalog.rs:39-1055`) + 2 `CLIENT_CATALOG_ENTRIES` (`client.rs:116-117`); fail-closed `Unknown` for unregistered names, `"*"`, `<unknown>`, and `RegistryProbe`. _(Note: `book/research/research-catalogue.md:5` still reflects the Nov 23 snapshot of 36 entries—22 newer providers from `#18429` need catalog refresh in Phase 3.)_ | Lumps deterministic pinned-dep reads (`blob.get`), replayable journals, graph-contained mutations (`kv.set`/`chat.say`), allowlisted HTTP (`http.fetch`), and arbitrary subprocesses (`exec.python`) into a single `Impure` bucket.                                           |
| **Embed vs. Integrate Algebra**            | `pkgs/id/crates/id-caps/src/composition_purity.rs:45-450`                                                                                  | `CompositionMode::{Embed, Integrate}`, `CapabilityProfile`, `evaluate()`, `check_cross_boundary_call()` emitting `ISOLATION_BOUNDARY_VIOLATION`, `check_integrated_import()`, and `build_ledgers()` creating `CompositionLedgers::{Isolated, Unified}` with `grant_on_use = false`.                                                                                                                                                                                                                                                                 | Evaluates binary `is_pure()` only; does not compute the composite workspace's total session risk envelope ($\Pi_{\text{envelope}}$) alongside $\Pi_{\text{self}}$, nor detect `Embed` non-interference breaches (shared writable channels or Tier 1–3 inspection escalation). |
| **Static Used-Cap Scan**                   | `pkgs/id/crates/id-caps/src/used_caps.rs:85-260`                                                                                           | Whole-closure Roc reference-graph over-approximation (`#5998`/`#10923`); computes `UsedCaps` + `PurityPartition { used_pure, used_impure, impurities, certified, certified_pure }`; R4 dynamically computed capability names insert `<unknown>` and clear `certified`.                                                                                                                                                                                                                                                                              | Derives binary `certified_pure` only; does not derive the minimal certified `PurityLevel` (`L1..L6`) or reject an app whose discovered-used set exceeds its declared `app.toml` `purity_level`.                                                                               |
| **Compile-Time Library Gate**              | `pkgs/id/crates/id-caps/src/library_gate.rs:203-392`, `library_manifest.rs:302-316`                                                        | Three `#5956` §3 subset checks (`transitive_reqs ⊆ platform_surface`, `transitive_reqs ⊆ world_requested`, `discovered_used ⊆ world_requested` + `⊆ declared`), exhaustive sorted `ExcessEntry` reporting, and `require_checked` URL provenance gate.                                                                                                                                                                                                                                                                                               | Distinguishes `is_pure()` (empty reqs, `#5994` §5.5) and `is_structurally_pure()`, but lacks 6-level compatibility checks (e.g., an `L2` world importing an `L3` library).                                                                                                    |
| **Registry Ceiling Audit (D7)**            | `pkgs/id/crates/id-caps/src/ceiling_audit.rs:146-184`                                                                                      | Enumerates all registered providers (`#18318`/`#7944`) and emits standing flags `IncludedAtEntry`, `SideContractViolation`, `UndescribableInDefaultCeiling`.                                                                                                                                                                                                                                                                                                                                                                                        | Does not yet flag purity-level mismatches or default-ceiling providers that break `L1`–`L3` containment assumptions.                                                                                                                                                          |
| **Disclosure Classes & Diff**              | `pkgs/id/crates/id-caps/src/cap_class.rs:45-142`, `cap_diff.rs:68-140`                                                                     | `CAP_CLASS_TABLE_VERSION = 3`, subsumption partial order (`cap.none ≼ layout.page ≼ layout.pages ≼ layout.background`, `net.host.<name> ≼ net.out`, `fs.sandbox ≼ fs.read.arbitrary`, `device.microphone ≼ device.microphone.capture`), fail-closed `CLASS_UNKNOWN`.                                                                                                                                                                                                                                                                                | Ready to surface per-slot vs. envelope purity deltas (`#12921`, `#14050`); needs purity-level badge & downgrade/upgrade diff rules.                                                                                                                                           |
| **HTTP Fetch Allowlist**                   | `pkgs/id/crates/id-caps/src/http_fetch_url.rs:34-103`                                                                                      | Exact normalized `host[:port]` matching (no wildcards, no implied subdomains, no URL credentials/userinfo, `http`/`https` GET-only).                                                                                                                                                                                                                                                                                                                                                                                                                | Lacks declarative path-prefix, method, freshness/TTL, header redaction, and optional fetch-response recording metadata needed for `L5`.                                                                                                                                       |
| **Pure Roc Platform**                      | `pkgs/id/examples/roc-world/platform-pure.roc:1-82`                                                                                        | Capability-free Roc platform omitting `RocCap`, `wants`, and `plaza_wants` at compile time (`wasm-ld` dead-strips host hooks).                                                                                                                                                                                                                                                                                                                                                                                                                      | Enforces `L1` compile-time capability absence for `roc-world` guests; needs sibling `L2` pinned-dep input binding and deterministic numeric profile.                                                                                                                          |
| **App & World Manifests**                  | `pkgs/id/crates/id-cli/src/app_manifest.rs:109-161`, `id-caps/src/world_manifest.rs:33-77`                                                 | `app.toml` parses optional `[app].purity`, `[app].default_composition_mode`, `[platforms].purity`, `[platforms].permissions` (all `deny_unknown_fields`). `world.toml` declares `module_hash`/`module_source`, `seed`, `grants`, `ceiling`, `profile`.                                                                                                                                                                                                                                                                                              | `purity` is currently an untyped `Option<String>` (`"pure"` / `"impure"`); `world.toml` has no `purity_level`, `fetch_policy`, `pinned_deps`, or `pipeline` schema yet.                                                                                                       |
| **Wasmtime Sandbox**                       | `pkgs/id/crates/id-worlds/src/sandbox.rs:153-236, 524, 586-587`; `id-worlds/Cargo.toml:100`                                                | Pins `wasmtime = "=49.0.7"` (Cranelift), `consume_fuel(true)`, non-trapping `epoch_interruption(true)` quantum yielding (`permit.yield_turn`, `UpdateDeadline::Continue(1)`), `max_wasm_stack(512 KiB)`, `wasm_multi_memory(false)`, `wasm_memory64(false)`, zero host imports (`sandbox.rs:524`), `StoreLimitsBuilder::memory_size` (`sandbox.rs:587`).                                                                                                                                                                                            | **Determinism Gap:** Does NOT enable `cranelift_nan_canonicalization(true)`, `relaxed_simd_deterministic(true)` / `wasm_relaxed_simd(false)`, `memory_init_cow(false)`, or upfront fixed-ceiling memory allocation.                                                           |
| **Compiled-World Cache**                   | `pkgs/id/crates/id-worlds/src/world_cache.rs:64-260`                                                                                       | BLAKE3 content-addressed compile cache with domain separation (`WORLD_KEY_DOMAIN`, `FUNCTION_KEY_DOMAIN`), length-prefixed canonical inputs, `CacheScope::{Author, Server, Public}`, **double-build determinism proof gating** (`proofs`), and **re-verify-on-hit** BLAKE3 check evicting corrupt artifacts.                                                                                                                                                                                                                                        | Covers compile-time artifacts only (`#5965`/`#6235`); provides the exact blueprint to extend into runtime execution memoization (`L1`–`L6`).                                                                                                                                  |
| **Signed Bundles, Receipts & Attestation** | `program_bundle.rs:44-158`, `attestation.rs:70-156`, `b19_signed_receipt.rs:30-245`, `existence_receipt.rs:79-243`, `hash_profile.rs:1-80` | Offline signed bundles with structural `lineage` (up to 256 ancestors) and duplicate-key JSON rejection (`#8794`); mutual-concession match attestation PoC (`GenesisAgreement`, `ResultClaim`, reconstruction-is-admission); B19 V2 Ed25519 receipts (`accepted`, `retained_until`, `verified_present`) with B05 signer binding and `stored_unverified` prohibition; streaming multi-profile `ProfileDispatch::verify_content`.                                                                                                                     | No `PhaseCapture` / `PhaseExecutionReceipt` / `MemoReceipt` binding yet; B19 uses SHA-256 payload digests while `world_cache`/`program_bundle` use BLAKE3 (must specify explicit hash-profile bridging!).                                                                     |
| **Transitive Purity Design Note**          | Open issue `#10405` §10 (`"Transitive capability purity — the union is the truth"`)                                                        | Establishes that external MCP exposure makes a world impure, transitive reachable world capabilities union into the true capability set, unscoped access to "any world" is unscoped/impure, and mutating pinned state invalidates purity dynamically.                                                                                                                                                                                                                                                                                               | Needs formal integration into the 6-level lattice as the `Integrate` join + $\top$ escalation rule.                                                                                                                                                                           |

### 1.2 External Primary Literature & Systems Crosswalk

| System / Paper                                        | Verified Primary Source                                                                                                                                                                                                                                                                                                                                                                                                                          | Core Mechanism                                                                                                                                                                                                                                                                                                                                                                                                                                         | What ID Track G Adopts                                                                                                                                                                                                                                 | What ID Track G Refines / Avoids                                                                                                                                                                                                                           |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Nix Purely Functional Deployment & CA-Derivations** | Eelco Dolstra (2006), _The Purely Functional Software Deployment Model_, PhD thesis, Utrecht Univ. (ISBN 90-393-4130-3) `[Bibliographic reference; full text not fetched on VM]`; `NixOS/nix` `doc/manual/source/store/derivation/outputs/content-address.md`                                                                                                                                                                                    | Pure build derivations take immutable cryptographic input closures and produce store outputs; content-addressed (CA) outputs derive identity solely from output bytes, enabling **early cutoff** when rebuilt inputs produce unchanged output hashes.                                                                                                                                                                                                  | **Level 2 (`ReproducibleWithDeps`)** contract (`f(input, pinned_deps) -> output`), fixed-output digest verification, and **early cutoff** in `L2` DAGs and `L6` multi-phase pipelines when gathered inputs hash identically.                           | Avoids Nix's ambient POSIX filesystem path conventions in app code; ID apps name content digests and storage needs, never host `/nix/store` paths.                                                                                                         |
| **Bazel / Remote Execution API (REAPI v2)**           | `bazelbuild/remote-apis` `build/bazel/remote/execution/v2/remote_execution.proto` (`ActionCache` L157, `Action` L674, `Command` L749, `Digest` L1177, `ActionResult` L1250)                                                                                                                                                                                                                                                                      | Content-addressed execution cache keyed by `Digest(Action)` containing `command_digest`, `input_root_digest`, `platform`, `salt`, `do_not_cache`, and `timeout` (L704-715).                                                                                                                                                                                                                                                                            | Domain-separated CAS action digests, explicit `salt` for bug/profile invalidation, `do_not_cache` escape hatch, and worker-agnostic platform descriptors.                                                                                              | **Strict Improvement:** REAPI puts wall-clock `timeout` inside the cache key (L704-715) so different timeouts cannot share hits; ID's deterministic Wasm fuel lets callers with `caller_fuel_limit >= entry.fuel_spent` safely share a single cache entry! |
| **Unison Content-Addressed Code**                     | `https://www.unison-lang.org/docs/the-big-idea/` & `unisonweb/unison`                                                                                                                                                                                                                                                                                                                                                                            | Definitions are identified by cryptographic hash of their AST/structure rather than mutable names; side effects are explicitly typed via algebraic **abilities**.                                                                                                                                                                                                                                                                                      | Decoupling code identity (`module_blake3` / `code_cid`) from human-friendly namespace aliases (`app.name`, `app.version`), making `L1`/`L2` memoization and remix lineage immune to renames (`research-provenance.md:17`).                             | Keeps ID's explicit signed release channels and TUF-like metadata (`research-developer.md:61`) for human trust rather than treating a bare hash as trust.                                                                                                  |
| **Koka Algebraic Effects**                            | `https://koka-lang.github.io/koka/doc/book.html` §3.2.1; Daan Leijen (2014/2017), _Koka: Programming with Row Polymorphic Effect Types_, MSFP / POPL `[Bibliographic reference; full text not fetched on VM]`                                                                                                                                                                                                                                    | Effect rows map directly to denotational domains (`total`: $\mathbb{Z} \to \mathbb{Z}$; `exn`: $\mathbb{Z} \to \mathbb{Z}+1$; `pure` = `exn+div`: $\mathbb{Z} \to (\mathbb{Z}+1)_\bot$; `st<h>`: state threading) with **effect masking** (`runST`-style isolation hiding local state from callers).                                                                                                                                                   | Formalizing ID's purity lattice as an effect/authority join-semilattice with explicit **containment masking** (`Embed` and `L6` capture boundaries mask inner effects from the isolated side's self-purity while preserving the outer risk envelope).  | ID enforces effects across untrusted polyglot/Wasm boundaries via host capabilities (`id-caps`), not solely via a single language's static typechecker.                                                                                                    |
| **Roc Functional Purity & Platforms**                 | `https://roc-lang.org/functional`; `pkgs/id/book/research/roc.md:28-30`                                                                                                                                                                                                                                                                                                                                                                          | Semantic immutability by default; local mutable variables (`for`/`while`) cannot escape or create shared mutable state; pure `->` vs. effectful `=>` (`!` suffix); **one platform per app** supplies all I/O.                                                                                                                                                                                                                                          | `platform-pure.roc` enforces zero ambient I/O at compile time; Roc's data-driven `wants` projection turns effects into host-mediated, auditable data values.                                                                                           | Language purity alone does NOT guarantee cross-CPU Wasm bit-determinism (`roc.md:69`); Wasmtime engine config must enforce NaN/SIMD/memory determinism.                                                                                                    |
| **Wasmtime Deterministic Execution**                  | `https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html`; `bytecodealliance/wasmtime` `crates/wasmtime/src/config.rs:1270, 1743`                                                                                                                                                                                                                                                                                                   | Identifies exact 5 sources of Wasm nondeterminism: (1) nondeterministic host imports, (2) IEEE-754 NaN payload variation (`cranelift_nan_canonicalization`, default `false`, affects `f32`/`f64`/`v128`), (3) Relaxed SIMD (`relaxed_simd_deterministic`, default `false`, or disable `wasm_relaxed_simd`), (4) `memory.grow`/`table.grow` host-OOM variation, (5) non-deterministic interruption & `memory_init_cow` fuel variation across platforms. | Defines ID's mandatory **`DeterminismProfile::StrictV1`** for `L1`/`L2`/`L3` and `L6` compute phases; identifies the exact missing flags in `sandbox.rs:153-167`.                                                                                      | Retains `sandbox.rs`'s non-trapping epoch quantum yield (`UpdateDeadline::Continue(1)`) which preserves determinism while enabling fair multi-tenant scheduling (`#15577`).                                                                                |
| **Temporal, Restate & `rr` Deterministic Replay**     | `https://docs.temporal.io/workflow-definition.md`; `https://docs.restate.dev/concepts/durable_execution`; `rr-debugger/rr`; O'Callahan et al. (2017), _Engineering Record and Replay for Deployability_, USENIX ATC `[Bibliographic reference; full text not fetched on VM]`                                                                                                                                                                     | Separate deterministic workflow/program logic from nondeterministic external interactions (Activities / `ctx.run` / syscalls), recording every nondeterministic outcome into a durable append-only journal/event history so replay skips live side effects and reproduces identical state.                                                                                                                                                             | **Level 3 (`JournalPure`)** contract: `time.now`, `random.u64`, external user/peer events, and host kernels are recorded as signed Track B journal entries (`IDEA-0449`), making offline replay and time-travel debugging (`IDEA-0456`) 100% pure.     | Unlike Temporal/Restate's central server-managed histories, ID journals are cryptographically signed, hash-chained graph objects verifiable offline by any peer (`IDEA-0006`).                                                                             |
| **Capability Confinement & Robust Composition**       | Butler W. Lampson (1973), _A Note on the Confinement Problem_, CACM 16(10):613–615 `[Bibliographic reference; full text not fetched on VM]`; Norm Hardy (1988), _The Confused Deputy_, ACM SIGOPS OSR 22(4):36–38 `[Bibliographic reference; full text not fetched on VM]`; Mark S. Miller (2006), _Robust Composition_, PhD thesis, Johns Hopkins Univ. (metadata verified at `https://papers.agoric.com/papers/robust-composition/full-text/`) | Lampson classifies leaks into **storage**, **legitimate**, and **covert** channels; Hardy demonstrates ambient-authority confused deputies; Miller formalizes object-capability (ocap) composition, defensive consistency, and authority attenuation.                                                                                                                                                                                                  | Directly grounds **Theorem 2's 4 `Embed` Breach Conditions** (storage = shared writable journal/KV; legitimate = Tier 1–3 layout introspection; covert = shared fuel/memory/resize timing) and proves why `layout` must hold only opaque slot handles. | Acknowledges honestly that microarchitectural timing covert channels (Spectre/cache timing) require OS process isolation beyond intra-process Wasm sandboxes.                                                                                              |
| **in-toto v1 & SLSA v1.0 Provenance**                 | `in-toto/attestation` `spec/v1/statement.md`; `https://slsa.dev/spec/v1.0/provenance`                                                                                                                                                                                                                                                                                                                                                            | Separates immutable content-addressed `subject` digests, `buildDefinition` (`buildType`, `externalParameters`, `resolvedDependencies`), and `builder.id` trust boundaries.                                                                                                                                                                                                                                                                             | Structures `ID-PCAP-v1` phase captures and execution receipts so third parties distinguish untrusted gathered parameters from verified compute kernels and runtime profiles.                                                                           | Replaces centralized X.509/OIDC transparency logs with local-first B05 Ed25519 peer/operator keys and B19 canonical binary receipts (`IDEA-0016`).                                                                                                         |

---

## 2. Formal 6-Level Purity & Reproducibility Taxonomy (`IDEA-0451`)

### 2.1 The Ordered Taxonomy & Fail-Closed Top Element ($\top$)

Refining `PROMPT.md` §Track G's starting sketch, every ID app, world, or compute kernel declares one of **six certified purity levels** ($L_1 \prec L_2 \prec L_3 \prec L_4 \prec L_5 \prec L_6$), sitting inside a bounded lattice whose bottom $\bot$ is the trivial identity unit and whose fail-closed top $\top$ (`UnscopedImpure`) captures any uncertified, dynamically constructed (`<unknown>`), wildcard (`"*"`), or unscoped external capability (such as arbitrary `net.connect`, arbitrary host FS, unconstrained `exec.python`, or unscoped external MCP per `#10405` §10):

```text
          ⊤  unscoped_impure       (Fail-closed: uncertified, "*", <unknown>, unscoped net/MCP/exec)
          ▲
         L6  gatherer_pipeline     (Two-tier: impure gatherer shell → frozen ID-PCAP-v1 → L1/L2 compute phases)
          ▲
         L5  fetch_impure          (≤ L4/L2/L3 except statically allowlisted external fetch set + optional recording)
          ▲
         L4  graph_contained       (Impure reactive/multi-writer, 100% confined inside capability-scoped ID graph)
          ▲
         L3  journal_pure          (Impure only in declared Track B journal(s); bit-reproducible given journal state)
          ▲
         L2  reproducible_with_deps (Nix-like: pure function of input + pinned immutable content-addressed deps)
          ▲
         L1  pure                  (Strict total/fuel-bounded f(input) → output; pure Roc; zero I/O or ambient reads)
          ▲
          ⊥  empty                 (Identity unit for algebraic composition)
```

> **Why `L6 GathererPipeline` sits at Level 6 yet provides stronger compute reproducibility than `L5`:**
> On the **authority/risk axis** (what an operator/user must grant the outer session), a Gatherer Pipeline may reach external services, human prompts (`form.present`), and multiple other apps/worlds during its `gather` phase—hence its outer session envelope is at least as broad as `L4`/`L5` ($L_6$). On the **replayability axis**, however, because `L6` enforces a strict architectural split—forbidding the compute phase from holding _any_ gatherer capability and forcing all gathered inputs through a content-addressed **Phase Input Capture (`ID-PCAP-v1`)** into an `L1` or `L2` compute kernel—every compute phase is **100% deterministically replayable offline**, unlike an unstructured `L5` app that mixes live HTTP calls and business logic in one mutable loop. An unstructured app with arbitrary external I/O and no capture-separated `L1`/`L2` phases **cannot** claim `L6`; it falls into fail-closed $\top$ (`unscoped_impure`).

### 2.2 Master Comparison Matrix Across All 6 Levels (+ Fail-Closed $\top$)

| Level      | Wire Identifier (`app.toml`)      | Mathematical Contract                                                                                                      | Allowed Capability Families                                                                                                                                                                                                                                                                                                                                        | Determinism & Replay Guarantee                                                                                                                                                                                    | Primary Enforcement Layers                                                                                                                                                                                                                  | Representative ID Apps (Shipped & Planned)                                                                                                                                                 |
| ---------- | --------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`L1`**   | `pure`                            | $f(x) \to y$ (total up to fuel trap)                                                                                       | Pure platform modules (`Key`, `Screen`, `RocJson`, `RocGrid`, `RocText`, `Term`, `Ui`, `Line`, `LayoutPure`, `Qr`, `Pdf`), `layout.self` (Tier 0), `embed.slot` (opaque handle only). Zero `RocCap` requests.                                                                                                                                                      | **Bit-identical** across all hosts/architectures under `DeterminismProfile::StrictV1` (canonical NaN, deterministic SIMD/no relaxed SIMD, deterministic fuel).                                                    | Compile-time `platform-pure.roc` (no `plaza_wants`) + `used_caps` `certified == true` + `StrictV1` Wasmtime + zero imports.                                                                                                                 | `layout` (meta-app), `qr` generator, `id-pdf` renderer, pure calculators (`IDEA-0452`), pure formatters/parsers, `id-layout` library.                                                      |
| **`L2`**   | `reproducible_with_deps`          | $f(x,\ D_{\text{pinned}}) \to y$ where $D_{\text{pinned}} = \{(n_i, h_i)\}$ immutable CIDs                                 | `L1` caps + read-only pinned immutable content-addressed dependency reads (`dep.read` by `ContentId`/BLAKE3: pinned blobs, verified pure libraries, immutable graph causal-cut snapshots). Zero writes, zero live clocks/RNG.                                                                                                                                      | **Bit-identical** given `(code_cid, input_cid, sorted_dep_cids, runtime_profile_id)`; safe for Nix-style CA caching & early cutoff.                                                                               | Manifest `[dependencies.pinned]` full-digest pin + `library_gate` `require_checked = true` + `ProfileDispatch::verify_content` before execution + `StrictV1` Wasmtime.                                                                      | Static `docs-viewer`/`decks` renderers over pinned blobs, Roclet pinned-cell notebooks (`roc.md:97`), compiler/bundler transforms, deterministic sprite-sheet packers.                     |
| **`L3`**   | `journal_pure`                    | $f(c, s_0, J_{[s_0..s_k]}) \to (M_k, J_{\text{out}})$                                                                      | `L2` caps + declared Track B journal(s) (`journal.read`, `journal.append` with `starting_id`/`latest_id`) + **journal-recorded host observations** (`time.now`, `time.tick`, `random.u64`, `players`, `players.list`, `world.info`, `device.info`, `form.present`/`result`/`cancel`) injected strictly as signed journal entries before `update`.                  | **Bit-reproducible offline** given `(code_cid, runtime_profile_id, starting_id, J_{[s_0..s_k]})` with **zero live host calls**; supports time-travel debugging (`IDEA-0456`) and match attestation (`IDEA-0310`). | Single-writer/signed hash-chain journal verifier (`IDEA-0449`) + replay-mode host interceptor (replays logged results, refuses live effect dispatch) + `StrictV1` Wasmtime.                                                                 | `chess`, `checkers`, `tic-tac-toe`, `space-invaders`, `asteroids`, `pacifism`, `burrow`, `colony`, `orbit`, `cells`, `territory`, `chip8`, `sketch`, `mind-map`, `sticky-didit`.           |
| **`L4`**   | `graph_contained`                 | Stateful reactive system over capability-scoped graph cut $G_{\text{cap}}$                                                 | `L3` caps + capability-scoped ID graph reads/writes/live-queries (`records.read`, `kv.*`, `blob.*`, `chat.say`, `chat.history`, `stream.post`, `schedule.*`, `notify`, `portal.send` to `<= L4` worlds, `ipc.*` to `<= L4` integrated apps, `fs.sandbox.*` if graph-backed, Tier 1–3 `layout.inspect.*` disclosed). **Zero** external network or raw host FS/exec. | **Impure (multi-writer, concurrent, reactive)**; **100% observable, auditable, and bounded inside the graph** (zero covert external side channels); reproducible _only_ if read causal cut is captured.           | Host `CapLedger` + B18 derived-visibility query filter (`IDEA-0003`) + explicit denial of all `ExternalIo` / external MCP providers.                                                                                                        | `irc`, `phpbb`, `twitter` (local ID), `instagram` (local ID), `lounge`, `notion`, `obsidian`, `jira`, `core-graph`, `graph-explorer`, `recommendations`, `qotd`, `default-view`.           |
| **`L5`**   | `fetch_impure`                    | `<= L4` (or `<= L2`/`L3` + fetch log) $\cup$ declared external fetch set $F_{\text{allow}}$                                | `L4` caps (or narrower baseline `base_level = L2                                                                                                                                                                                                                                                                                                                   | L3                                                                                                                                                                                                                | L4`) + statically declared `http.fetch` allowlist (`host[:port]`, method, path prefix, max bytes, TTL, secret-strip policy) + optional `fetch.record` into graph/journal blobs. **Everything outside $F\_{\text{allow}}$ stays contained.** | Impure with respect to live external endpoints in $F_{\text{allow}}$; **auditable & replayable** whenever `record_fetches = true` freezes responses as content-addressed blobs.            | `http_fetch_url.rs` exact normalized `host[:port]` gate + per-hop redirect re-validation + method/path/size enforcement + zero system-proxy bypass (`id-worlds/Cargo.toml:84`). | `html-viewer`, `gemini-viewer`, `gopher-viewer`, weather/RSS/API feed readers, ATProto/ActivityPub read bridges, external schema fetchers. |
| **`L6`**   | `gatherer_pipeline`               | Repeated cycle: $\text{gather}_k \to \text{capture}(I_k) \to \text{compute}_{L_1/L_2}(K_k, I_k) \to O_k \to \text{emit}_k$ | **Split privilege:** Outer Gatherer Shell holds declared `L4`/`L5`/human-prompt/external-bridge caps; each Compute Phase Kernel holds **strictly `L1` or `L2` caps only** (enforced on separate Wasmtime `Store` with zero gatherer handles).                                                                                                                      | Outer gather phase is impure & witness-signed; **every compute phase is 100% bit-reproducible offline** from `ID-PCAP-v1` captures; full multi-phase run replays deterministically from captured bundles.         | Two-store runtime split + `ID-PCAP-v1` capture sealing before kernel launch + kernel `L1`/`L2` certification check + chained `prev_phase_receipt_cid` verification.                                                                         | Multi-phase research/digest pipelines, moderation-as-app triage pipelines, tournament bracket/rating adjudicators, financial/supply reconciliation pipelines, AI-assisted report builders. |
| **$\top$** | `unscoped_impure` _(fail-closed)_ | Arbitrary uncertified / unscoped side effects                                                                              | Wildcard `"*"`, R4 `<unknown>`, unregistered names, unscoped `net.connect`, unconstrained `exec.python`, raw client FS (`client.file.read`), raw sensors (`loc.*`, `speech.*`), external MCP (`#10405` §10), unscoped cross-world targeting.                                                                                                                       | **No reproducibility or containment guarantee**; never eligible for shared runtime memoization.                                                                                                                   | Fail-closed classification; triggers mandatory explicit operator + user consent (`CLASS_UNKNOWN` / sensor two-key gate); never downgradable by declaration.                                                                                 | `telnet-viewer`, `ssh-viewer`, unrestricted Python `sheets`/`notebook` kernels (until pinned Wasm-Python `L2`/`L6` split), `file-explorer` (host FS), external MCP tool bridges.           |

---

### 2.3 Detailed Per-Level Specifications (Contracts, Schemas, Admission, and Fail-Closed Rules)

#### Level 1 — `Pure` (`purity_level = "pure"`)

- **Formal Contract:** An `L1` app is a total (up to deterministic fuel exhaustion) pure mathematical function:
  $$\text{init} : \text{U64} \to M, \quad \text{update} : (M, \text{U64}, \text{Str}) \to M, \quad \text{view} : M \to \text{Str}, \quad \text{layout} : (M, \text{U64}, \text{U64}) \to \text{Str}$$
  with zero ambient reads, zero mutable external state, zero network/FS/clock/RNG access, and bit-identical outputs across all conforming hosts.
- **Allowed Capabilities:** Strictly the `14` currently `PurityClass::Pure` entries in `world_caps/purity.rs:73-75` (`Key`, `Screen`, `RocJson`, `RocGrid`, `RocCap` _[only if zero runtime requests emitted; omitted entirely on `platform-pure.roc`]_, `RocText`, `Term`, `Ui`, `Line`, `LayoutPure`, `Qr`, `Pdf`, `layout.self`, `embed.slot`). Note: `RocCap` is pure as a _module_ (building JSON strings), yet an `L1` app MUST NOT export `plaza_wants` or emit any non-empty request/subscription list; compiling against `pkgs/id/examples/roc-world/platform-pure.roc` guarantees this structurally at link time.
- **Determinism Requirements (`DeterminismProfile::StrictV1`):**
  1. Zero Wasm imports (`sandbox.rs:524` already enforces this).
  2. `config.cranelift_nan_canonicalization(true)` (`wasmtime` `config.rs:1743`) so every `f32`/`f64`/`v128` NaN produces the canonical quiet NaN bit pattern identically on x86-64 and ARM64.
  3. `config.wasm_relaxed_simd(false)` (or `config.relaxed_simd_deterministic(true)`, `config.rs:1270`) and `config.wasm_threads(false)`.
  4. `config.consume_fuel(true)` + `config.memory_init_cow(false)` (per Wasmtime determinism docs, so instantiation fuel is identical across OS/kernels).
  5. Upfront memory allocation up to `StoreLimits::memory_bytes` (or fixed `min == max` linear memory; `world_compile.rs:36` already builds with `--wasm-memory=8454144` = 129 pages) so `memory.grow` never fails nondeterministically due to host memory pressure.
  6. `epoch_interruption(true)` is permitted **only** in non-trapping yield mode (`sandbox.rs:227-236` returning `UpdateDeadline::Continue(1)`), never as a guest-visible trap.
- **Static & Runtime Admission Checks:**
  - _Compile/Static:_ Platform is `platform-pure.roc` (or equivalent pure target); `plaza_wants` export is absent (or statically certified empty); `used_caps.is_certified_pure() == true`; all imported libraries pass `library_gate::check_import` with `require_checked = true` and level $\preceq L_1$.
  - _Runtime:_ `CapLedger` ceiling is restricted to `L1`-admissible caps (`layout.self`, `embed.slot`); any unexpected host call or `plaza_wants` emission traps/refuses immediately with `CapErrorCode::PurityLevelViolation` (`purity_level_violation`).
- **Failure / Violation Handling (Fail-Closed):** If static analysis encounters an R4 dynamic capability string (`<unknown>`), an uncertified partial scan, or any `>= L2` capability, admission refuses compilation/install with `IMPORT_REQUIREMENT_UNMET` / `purity_declaration_mismatch` listing the exact offending capability names exhaustively. Never silently downgrade an `L1` declaration to `L4`!

#### Level 2 — `ReproducibleWithDeps` (`purity_level = "reproducible_with_deps"`)

- **Formal Contract (Nix CA-Derivation Model):**
  $$f : (\text{input}, \text{Deps}_{\text{pinned}}) \to \text{output}$$
  where $\text{Deps}_{\text{pinned}} = \{(n_1, h_1, p_1), \dots, (n_m, h_m, p_m)\}$ is a finite, lexicographically sorted set of immutable content-addressed objects (blobs, verified libraries, or pinned immutable graph causal-cut snapshots) identified by self-describing `ContentId` + `HashProfile` (`id-core/src/hash_profile.rs`). Re-running $f$ on the same `(code_cid, input_cid, sorted_dep_cids, runtime_profile_id)` produces bit-identical content-addressed output from cache or fresh execution.
- **Allowed Capabilities:** All `L1` capabilities PLUS a new strictly read-only immutable capability **`dep.read`** (keyed strictly by declared logical slot name or pinned `ContentId` digest present in `[dependencies.pinned]`; zero mutable key lookups, zero directory listing, zero unpinned `blob.get` or live `records.read`).
- **Static & Runtime Admission Checks:**
  - Every dependency slot in `[dependencies.pinned]` MUST specify a full cryptographic digest (`blake3:<64-hex>` or `id_shape::ContentId` — short hex prefixes allowed in dev mode are refused at `L2` release admission, closing the gap noted in `research-developer.md:30`).
  - Before instantiation, the host verifies every pinned dependency byte stream via `ProfileDispatch::verify_content` (`hash_profile.rs:22`) — never trusting delivering peers (`IDEA-0006`).
  - `library_gate::check_import` runs with `require_checked = true` (refusing `UnverifiedProvenance` URL imports, `library_gate.rs:351-367`).
  - Runs under `DeterminismProfile::StrictV1`.
- **Failure / Violation Handling (Fail-Closed):** Attempting `dep.read` for a digest not in the declared pinned closure fails closed with `purity_level_violation` (`undeclared_dependency`). A missing or digest-mismatched dependency aborts execution before guest entry (`dep_verification_failed`) rather than substituting a "latest" version or returning empty bytes.

#### Level 3 — `JournalPure` (`purity_level = "journal_pure"`)

- **Formal Contract (Temporal/Restate + Track B Signed Journal Model):**
  $$\text{replay}(c,\ P_{\text{rt}},\ s_0,\ J_{[s_0..s_k]}) = (M_k,\ \text{records}_k)$$
  An `L3` app is stateful across time and users, and may observe host nondeterminism (`time.now`, `time.tick`, `random.u64`, `players`, `form.result`, or versioned host numeric kernels per `roc.md:105`), **under one ironclad invariant**: _every_ nondeterministic input and _every_ admitted host provider result MUST be persisted as a signed, hash-chained entry in the app's declared Track B journal(s) (`IDEA-0449`) with `(starting_id, latest_id)` cursor semantics **before** being fed to the guest's pure `update(model, participant_id, event)` reducer.
- **Allowed Capabilities:** All `L2` capabilities + declared Track B journal handles (`journal.read`, `journal.append`) + **journal-recorded host providers**: `time.now`, `time.tick`, `random.u64`, `players`, `players.list`, `world.info`, `device.info`, `form.present`, `form.cancel`, `form.result`.
- **Explicit Nondeterminism Handling (Avoiding Temporal's Replay Pitfalls):**
  - When running **live**, the guest emits `wants` (`{"cap": "random.u64", "req_id": "..."}`); the host draws entropy, appends a signed `HostResult { req_id, cap, payload, prev_entry_id }` entry to the journal, and delivers that exact entry to `update(model, 0, result_json)`.
  - When running in **replay / verification / time-travel debug mode (`IDEA-0456`, `IDEA-0310`)**, the host **disables all live provider executors** (`roc.md:13`: _"A replicated reader or replay does not issue live effects"_) and feeds the exact verified journal entries from `starting_id` through `latest_id`. If the guest's `wants` during replay requests a provider call whose `(req_id, cap, canonical_args_digest)` disagrees with the recorded journal entry, replay halts immediately with **`JournalDivergenceError`** (matching Temporal's non-determinism detection, without silent healing!).
  - Forgery defense (`IDEA-0449`): Only entries signed by the journal's authorized writer capability (single-writer world host key, or mutual-concession multi-player keys as in `attestation.rs:70-135`) and hash-chained to `prev_entry_id` are admitted; forged predecessor claims are rejected deterministically at ingest (`IDEA-0006`).
- **Determinism Requirements:** `DeterminismProfile::StrictV1` + pinned `(code_cid, abi_version, event_codec_version, runtime_profile_id)`.
- **Failure / Violation Handling (Fail-Closed):** Any attempt by an `L3` app to write outside its declared journal(s) (e.g., `stream.post`, `http.fetch`, mutable cross-world `kv.set`) fails static admission (`purity_declaration_mismatch`) and runtime ceiling enforcement (`outside_ceiling` / `purity_level_violation`).

#### Level 4 — `GraphContained` (`purity_level = "graph_contained"`)

- **Formal Contract:** All inputs, queries, live subscriptions, and outputs flow exclusively through capability-scoped ID graph objects, typed links, journals, and content-addressed blobs (`IDEA-0003`, `IDEA-0449`, `IDEA-0450`). An `L4` app is **genuinely impure** (multi-writer, concurrent, reactive to external graph mutations by other users/apps/agents), yet **100% observable, auditable, and strictly confined within the ID graph**: zero covert external network traffic, zero raw host OS filesystem paths, zero arbitrary native subprocesses.
- **Allowed Capabilities:** All `L3` capabilities + capability-scoped graph & workspace providers: `records.read`, `kv.get`, `kv.set`, `kv.delete`, `blob.get`, `blob.put`, `blob.delete`, `chat.say`, `chat.history`, `stream.post`, `schedule.at`, `schedule.cancel`, `notify`, Track C live graph queries (`graph.query`, `graph.subscribe`, `graph.mutate`), `portal.send` (only when every target world in the static allowlist is $\preceq L_4$), `ipc.call`/`ipc.subscribe` (only to `<= L4` integrated peers), `fs.sandbox.read`/`fs.sandbox.write` (when operator-backed inside graph/blob storage per Track B storage abstraction), and disclosed Tier 1–3 `layout.inspect.*` (ambient workspace metadata, explicitly escalated and disclosed via `cap_class.rs:99-109`).
- **Observability & Containment Guarantee:** Every state read and state write passes through `id-store` / `id-events` admission (`IDEA-0007`, B32) and B18 visibility filtering (`research-contracts.md:11`). An operator can inspect the complete audit trail of what graph objects an `L4` world read or wrote without needing packet capture or OS syscall tracing.
- **Failure / Violation Handling (Fail-Closed):** Any `http.fetch`, `net.connect`, `exec.python`, `client.file.read`, external MCP tool, or `portal.send` to an `L5`/`L6`/$\top$ or unscoped target is refused at static admission and runtime `CapLedger` dispatch (`purity_level_violation`).

#### Level 5 — `FetchImpure` (`purity_level = "fetch_impure"`)

- **Formal Contract:** Reproducible or graph-contained (`base_level` $\in \{L_2, L_3, L_4\}$) **except** for an explicitly declared, statically allowlisted external fetch set $F_{\text{allow}} = \{r_1, \dots, r_k\}$. Every interaction outside $F_{\text{allow}}$ obeys `base_level`'s strict containment rules.
- **Declared Fetch Policy Schema (Extending `http_fetch_url.rs`):** Each allowlist rule $r_i$ declares:
  - `host`: exact normalized `host[:port]` (zero wildcards, zero implied subdomains, zero URL userinfo — enforced by `http_fetch_url::http_fetch_entry_admits`, `http_fetch_url.rs:55-84`).
  - `schemes`: subset of `["https"]` (default; `"http"` requires explicit `allow_plaintext = true` opt-in & warning).
  - `methods`: default `["GET"]` (matching `catalog.rs:219`; `"HEAD"` optional; mutating `"POST"`/`"PUT"`/`"DELETE"` forbidden in `L5` unless explicitly tagged `mutating = true`, which triggers a separate `net.write.<host>` disclosure class and forbids automatic retry per `research-authority.md:42`!).
  - `path_prefixes`: e.g., `["/gridpoints/", "/stations/"]` (canonicalized, dot-segment-free).
  - `max_response_bytes`: bounded $\le$ `MAX_HTTP_FETCH_RESPONSE_BYTES`.
  - `freshness_ttl_secs`: explicit cache freshness policy (`0` = always fresh, `> 0` = cacheable).
  - `strip_headers`: mandatory default stripping of `Authorization`, `Cookie`, `Set-Cookie`, `Proxy-Authorization`, `X-API-Key` before logging/capture.
  - `record_fetches`: `"off" | "digest_only" | "full_body"` — when `"full_body"`, the host stores each canonical HTTP response `(final_url, status, normalized_headers, body_blake3)` as an immutable Track B blob/journal record, making past `L5` executions **auditable and offline-replayable**!
- **Allowed Capabilities:** `base_level` capabilities + `http.fetch` (strictly scoped to $F_{\text{allow}}$) + protocol-specific read-only fetch equivalents (`gemini.fetch`, `gopher.fetch` under identical exact-host allowlist rules).
- **Failure / Violation Handling (Fail-Closed):** Any fetch to a host, port, scheme, method, or path prefix outside $F_{\text{allow}}$—including via HTTP 30x redirects (every redirect hop MUST be re-validated against $F_{\text{allow}}$ and private/loopback SSRF IP ranges blocked!)—fails closed with `cap_denied` / `fetch_outside_allowlist`. Unscoped `http.fetch` (empty/wildcard host allowlist) or raw `net.connect` is **rejected as `L5`** and forced to fail-closed $\top$ (`unscoped_impure`).

#### Level 6 — `GathererPipeline` (`purity_level = "gatherer_pipeline"`)

- **Formal Contract:** A structured, multi-phase pipeline splitting **impure data gathering** from **pure/reproducible computation**:
  $$\text{Phase } k \in \{0, \dots, N-1\}: \quad I_k \xleftarrow{\text{gather}_k(\text{Shell}, O_{k-1})} \text{freeze}_{\text{BLAKE3}} \xrightarrow{\text{ID-PCAP-v1}} (O_k, \text{NextPlan}_k) = \text{Compute}_{L_1/L_2}(K_k, I_k, D_k)$$
  1. **Gather Step (Impure Outer Shell):** Collects raw inputs from declared external services (`L5`), graph queries/other apps (`L4`), journals (`L3`), or interactive human prompts (`form.present`), strips credentials, and writes an immutable, content-addressed **Phase Input Capture (`I_k`)** into the store.
  2. **Freeze Boundary:** The host seals `I_k` with its BLAKE3 Merkle root `input_bundle_cid` and (optionally) signs a **Gatherer Witness Assertion**.
  3. **Compute Step (Pure `L1` or `L2` Kernel):** The host instantiates the declared compute kernel $K_k$ in a **fresh, isolated `DeterminismProfile::StrictV1` Wasmtime `Store`** holding **ZERO gatherer capabilities**, passes ONLY `(input_bundle_cid, dep_closure_cid)` by value, and collects canonical outputs `output_bundle_cid` + `next_phase_plan` (declaring what to gather for phase $k+1$, or `Done`).
  4. **Emit Step (Optional Controlled Side Effect):** After compute verification, the outer shell may emit certified outputs back to the graph/stream/journal (never executed during replay!).
- **Admission Checks:** Every declared phase kernel $K_k$ MUST independently pass **`L1` or `L2` static and runtime certification**! A pipeline that invokes an `L4`/`L5` kernel inside a compute phase fails admission (`pipeline_kernel_not_pure`).
- **Failure / Violation Handling (Fail-Closed):** If a compute kernel attempts any non-`L1`/`L2` capability, or if capture sealing fails (e.g., unstripped secret detected by host policy or oversize bundle), the phase aborts cleanly with zero side-effect emission (`phase_capture_aborted` / `purity_level_violation`).

### 2.4 Unified `app.toml`, `world.toml`, and Graph Manifest Schema

Extending `pkgs/id/crates/id-cli/src/app_manifest.rs:109-161` and `pkgs/id/crates/id-caps/src/world_manifest.rs:33-77` with 100% backward compatibility (legacy `purity = "pure"` maps to `purity_level = "pure"`; legacy `purity = "impure"` triggers migration warning and derives minimum level from `permissions`, failing closed to `unscoped_impure` if unknown/wildcard):

```toml
# Example 1: Level 5 FetchImpure App (app.toml)
[app]
id = "weather-forecast"
name = "Weather Forecast"
version = "0.2.0"
purity_level = "fetch_impure"          # pure | reproducible_with_deps | journal_pure | graph_contained | fetch_impure | gatherer_pipeline
default_composition_mode = "embed"     # embed | integrate

[purity]
schema_version = 1
base_level = "journal_pure"            # For L5: containment level outside declared fetch set (L2 | L3 | L4)
determinism_profile = "strict-v1"      # Required for L1, L2, L3, and L6 compute phases
record_fetches = "full_body"           # off | digest_only | full_body

[[purity.fetch_allow]]
host = "api.weather.gov"               # Normalized exact host[:port] per id-caps/src/http_fetch_url.rs
schemes = ["https"]
methods = ["GET"]
path_prefixes = ["/gridpoints/", "/points/"]
max_response_bytes = 262144
freshness_ttl_secs = 900
strip_headers = ["authorization", "cookie", "set-cookie", "x-api-key"]

# Example 2: Level 6 GathererPipeline Manifest (pipeline.toml / [purity.pipeline] in app.toml)
[purity.pipeline]
gatherer_level = "fetch_impure"        # Declared outer shell cap ceiling (L4 | L5 | unscoped_impure)
capture_format = "id-pcap-v1"
max_phases = 16
redaction_mode = "public_replayable"   # public_replayable | scoped_replayable

[[purity.pipeline.phases]]
name = "normalize-and-score"
kernel_purity = "reproducible_with_deps"  # MUST be "pure" (L1) or "reproducible_with_deps" (L2)
kernel_module_blake3 = "a3f1...64hex..."
pinned_deps = [
  { slot = "scoring-weights", cid = "blake3:9d4c...64hex..." }
]
```

And in the **ID Graph Manifest Object** (stored as a signed `id-events` graph object linked via `id://`):

- Every published app/world carries `purity_self`, `purity_envelope`, `used_caps_certified: bool`, `runtime_profile_id`, `fetch_allow_digest`, and (for `L6`) `phase_kernels: Vec<(phase_name, kernel_cid, kernel_purity_level)>`, allowing clients to perform **zero-trust pre-flight inspection** (`IDEA-0447`) before connecting or executing a single instruction.

---

## 3. Mandatory Sub-Deliverable: Phase Capture & Deterministic Replay Format (`ID-PCAP-v1`)

To make `L6 GathererPipeline` runs (as well as `L5` recorded-fetch audits and `L2` multi-step builds) **100% replayable offline, verifiable without trusting the executing node, and safe against secret leakage**, we specify **`ID-PCAP-v1`**.

### 3.1 Canonical Bundle & Graph-Native Representation

`ID-PCAP-v1` has two lossless, bijective encodings:

1. **Graph-Native Representation** (for live ID stores and iroh P2P sync): Each phase is an immutable signed graph object (`kind = "id.pcap.phase.v1"`) whose fields link Track B `IDEA-0450` content-addressed blobs (for large captured inputs/outputs without bloating the triple store) and chain linearly via `prev_phase_receipt_cid` (reusing `IDEA-0449` forgery-resistant linked-list journal mechanics).
2. **Portable Single-File Archive (`*.idpcap`, mirroring `program_bundle.rs:24-29`):**
   ```text
   PCAP_MAGIC     = b"developing-today/id-phase-capture/v1\n"
   u32 LE manifest_len | canonical_manifest_json   (sorted keys, UTF-8, duplicate-key refused via id_core::json_unique)
   u32 LE phase_count  | repeated phase_count times:
     u32 LE record_len | canonical_phase_record_json
     u32 LE receipts_len | canonical_receipts_bin   (length-prefixed B19/Ed25519 receipts)
   u32 LE blob_count   | repeated blob_count times (sorted ascending by blake3_hex):
     32-byte blake3_digest | u64 LE byte_len | raw_blob_bytes
   ```

### 3.2 Exact Canonical `PhaseRecord` Schema & Domain-Separated BLAKE3 Commitments

Every digest uses **domain-separated, length-prefixed BLAKE3** (matching `world_cache.rs:107-164` conventions) and self-describing `id_core::hash_profile` tokens so future hash agility is preserved:

- **Input Bundle CID:**
  `input_bundle_cid = BLAKE3("id-pcap-input-bundle-v1\0" || len(slots) || for (slot_name, content_type, visibility, blob_cid, byte_len, provenance_digest) sorted by slot_name)`
- **Dependency Closure CID:**
  `dep_closure_cid = BLAKE3("id-pcap-dep-closure-v1\0" || len(deps) || for (dep_slot, dep_cid) sorted by dep_slot)` (empty closure hashes to a fixed constant for `L1` kernels, matching `world_cache.rs:119-130`).
- **Output Bundle CID:**
  `output_bundle_cid = BLAKE3("id-pcap-output-bundle-v1\0" || len(outputs) || for (out_slot, content_type, blob_cid, byte_len) sorted by out_slot || records_digest || next_phase_plan_digest)`
- **Phase Record Digest (Subject of Receipts & Chaining):**
  `phase_record_cid = BLAKE3("id-pcap-phase-record-v1\0" || canonical_phase_record_bytes)`

```json
{
  "schema": "id-pcap-v1",
  "run_id": "blake3:4e7b...64hex...",
  "pipeline_manifest_cid": "blake3:19a0...64hex...",
  "phase_index": 1,
  "phase_name": "normalize-and-score",
  "prev_phase_receipt_cid": "blake3:88c2...64hex...",
  "kernel": {
    "purity_level": "reproducible_with_deps",
    "module_cid": "blake3:a3f1...64hex...",
    "abi": { "family": "plaza", "version": 1 },
    "compiler_blake3": "blake3:77d1...64hex...",
    "platform_tree_hash": "blake3:52ef...64hex...",
    "used_caps_certified": true
  },
  "runtime_profile": {
    "profile_id": "id-wasmtime-strict-v1",
    "wasmtime_version": "49.0.7",
    "nan_canonicalization": true,
    "relaxed_simd": false,
    "memory_init_cow": false,
    "wasm_threads": false,
    "memory_max_bytes": 16777216,
    "fuel_schedule_version": "wasmtime-49.0.7-cranelift-v1",
    "fuel_limit": 50000000,
    "fuel_spent": 1428901
  },
  "inputs": {
    "input_bundle_cid": "blake3:f012...64hex...",
    "redaction_mode": "public_replayable",
    "slots": [
      {
        "slot_name": "weather_forecast_json",
        "content_type": "application/json",
        "visibility": "public",
        "blob_cid": "blake3:c81e...64hex...",
        "byte_len": 4812,
        "provenance": {
          "source_kind": "http_fetch",
          "normalized_host": "api.weather.gov",
          "method": "GET",
          "path": "/gridpoints/LOT/75,73/forecast",
          "http_status": 200,
          "captured_at_logical": 1764704400,
          "stripped_headers": ["authorization", "cookie"]
        }
      }
    ]
  },
  "dep_closure_cid": "blake3:9d4c...64hex...",
  "outputs": {
    "output_bundle_cid": "blake3:2b99...64hex...",
    "records_cid": "blake3:61a4...64hex...",
    "next_phase_plan_cid": "blake3:00e7...64hex...",
    "outcome": "ok"
  }
}
```

### 3.3 Cryptographic Signing & Binding to `IDEA-0016` / B19 Shared Receipt Contract

In alignment with `IDEA-0016` (_"One receipt contract for all artifacts — sign only what receipt accepts"_) and `pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs:30-245`, `ID-PCAP-v1` enforces a **two-role signature separation** (inspired by in-toto/SLSA and Hardy's sealer/unsealer separation in `research-authority.md:24`):

1. **Gatherer Witness Receipt (`role = gatherer_witness`):** Signed by the gathering host's B05-bound Ed25519 key over `SHA-256(phase_record_cid)` _(binding into B19's 32-byte `payload_digest` without breaking B19's existing SHA-256 wire layout, OR via an additive B19 v2 tag `TAG_PHASE_EXECUTED = 0x04` carrying `phase_record_cid` directly)_. This is a **non-repudiable provenance claim**: _"Gatherer key $K_G$ asserts that slot `weather_forecast_json` had BLAKE3 digest `c81e...` when fetched from `api.weather.gov` at logical time $T$."_ An offline verifier cannot re-contact `api.weather.gov` in the past, so this signature establishes accountability for the gathered inputs.
2. **Compute Verifier Receipt (`role = compute_verifier`):** Signed by the executing host (and optionally co-signed by independent verifier peers!) over `phase_record_cid` under domain `b"id-purity/phase-receipt/v1\0"`. Crucially, per **`IDEA-0006` (Reconstruction is Admission)**, **a Compute Verifier Receipt is NEVER a substitute for verification when policy requires proof**: any offline node holding the `ID-PCAP-v1` bundle can re-run `kernel.module_cid` on `inputs` + `dep_closure_cid` and mathematically verify `output_bundle_cid` from first principles—and if a signed Compute Verifier Receipt asserts a _wrong_ `output_bundle_cid`, that signed receipt becomes **cryptographic fraud evidence** feeding B02/B28 builder quarantine (`research-authority.md:16`)!
3. **Sign-Time Refusal (`IDEA-0016`):** The receipt issuer MUST run the exact same structural validation (duplicate-key check, `kernel.purity_level ∈ {pure, reproducible_with_deps}`, `used_caps_certified == true`, BLAKE3 blob verification, `prev_phase_receipt_cid` continuity) **before signing**; unsigned local observations (`stored_unverified`) can never be encoded or accepted as a `PhaseExecutionReceipt` (`b19_signed_receipt.rs:19-23`).

### 3.4 Privacy & Secret Redaction Rules for Captured Inputs

Gathering from authenticated APIs, private graph spaces, or human forms creates a classic tension between **replayability** and **confidentiality**. `ID-PCAP-v1` resolves this with three non-negotiable rules:

1. **Rule 1 — Pre-Capture Credential Stripping (Zero-Persistence Secrets):** The host fetch/gather proxy MUST strip all authentication secrets (`Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie`, `X-API-Key`, OAuth bearer tokens, session cookies, URL userinfo already banned by `http_fetch_url.rs:46-48`, and raw ID capability bearer tokens) **in host memory before hashing or writing the capture blob**. Stripped header names (never values!) are recorded in `provenance.stripped_headers` for audit transparency. A secret that never enters `inputs.slots` can never leak into a replay bundle.
2. **Rule 2 — Public-Replayable vs. Scoped-Replayable Split (Honest Replayability):**
   - **`public_replayable`:** Every input blob read by the compute kernel contains zero private/redacted bytes. Any peer—even an unprivileged third-party auditor—can verify every compute phase offline with 100% fidelity.
   - **`scoped_replayable`:** Sensitive input slots (e.g., private B18 graph records or PII) are stored as **AEAD-encrypted blobs** keyed to a capability/MLS epoch key (`research-authority.md:30`), while the `PhaseRecord` carries BOTH the plaintext BLAKE3 `plaintext_commitment` (salted with a per-slot 32-byte nonce stored inside the encrypted envelope so unauthorized observers cannot brute-force low-entropy plaintexts or probe hash membership!) AND the `ciphertext_cid`.
     - _Authorized holders_ (with the B18 scope key) decrypt the slot, verify `BLAKE3(nonce || plaintext) == plaintext_commitment`, and run full offline deterministic replay.
     - _Unauthorized observers_ verify chain continuity, signatures, and public phases WITHOUT learning private plaintext or even probing whether a known plaintext appeared (preventing the Tahoe-LAFS hash-membership oracle noted in `research-authority.md:26`!).
3. **Rule 3 — Never Silently Replay Through a Redacted Tombstone:** If a verifier lacks decryption authority for a required `scoped_replayable` input slot, the replay algorithm MUST return `ReplayVerdict::RedactedInputUnavailable { phase, slot }`—never substitute an empty byte slice or fake success.

### 3.5 Offline Deterministic Replay Verification Algorithm

```rust
// Conceptual specification of offline ID-PCAP-v1 verifier (zero network, zero live providers)
pub fn verify_phase_capture_offline(
    archive: &PhaseCaptureArchive,
    b05_registry: &BindingRegistry,
    blob_store: &dyn ContentAddressedBlobReader,
    key_ring: &ScopedDecryptionKeys,
    policy: &ReplayPolicy,
) -> ReplayVerdict {
    // 1. Canonical parse (duplicate-key refusal via id_core::json_unique)
    let manifest = match parse_canonical_manifest(&archive.manifest_bytes) {
        Ok(m) => m,
        Err(e) => return ReplayVerdict::MalformedArchive(e),
    };
    let mut expected_prev_receipt_cid = manifest.genesis_anchor_cid;

    for (idx, phase) in archive.phases.iter().enumerate() {
        // 2. Phase index and hash-chain continuity (prevents drop/reorder/splice)
        if phase.phase_index != idx as u64 || phase.prev_phase_receipt_cid != expected_prev_receipt_cid {
            return ReplayVerdict::ChainBroken { phase: idx };
        }
        // 3. Cryptographic verification of Gatherer Witness & Compute Verifier receipts (B05 + Ed25519)
        let phase_cid = blake3_domain(b"id-pcap-phase-record-v1\0", &phase.canonical_bytes);
        if let Err(e) = verify_receipts(&phase.receipts, phase_cid, b05_registry, policy) {
            return ReplayVerdict::SignatureInvalid { phase: idx, detail: e };
        }
        // 4. Static purity admission of the phase compute kernel (MUST be certified L1 or L2!)
        if !matches!(phase.kernel.purity_level, PurityLevel::L1Pure | PurityLevel::L2ReproducibleWithDeps)
            || !phase.kernel.used_caps_certified
        {
            return ReplayVerdict::KernelPurityViolation { phase: idx };
        }
        // 5. Verify kernel bytes, pinned dep closure, and input slots by BLAKE3 reconstruction
        let kernel_bytes = verify_blob(blob_store, &phase.kernel.module_cid)?;
        let dep_map = resolve_and_verify_deps(blob_store, &phase.dep_closure_cid)?;
        let input_slots = match resolve_and_decrypt_inputs(blob_store, &phase.inputs, key_ring) {
            Ok(slots) => slots,
            Err(InputErr::RedactedKeyMissing(slot)) => {
                return ReplayVerdict::RedactedInputUnavailable { phase: idx, slot };
            }
            Err(InputErr::DigestMismatch(slot)) => {
                return ReplayVerdict::InputDigestMismatch { phase: idx, slot };
            }
        };
        // 6. Instantiate isolated StrictV1 Wasmtime Store (ZERO host imports, ZERO live providers,
        //    cranelift_nan_canonicalization=true, relaxed_simd=false, memory_init_cow=false)
        let sandbox = Sandbox::from_determinism_profile(&phase.runtime_profile)?;
        let exec = sandbox.execute_captured_phase(
            &kernel_bytes,
            &input_slots,
            &dep_map,
            phase.runtime_profile.fuel_limit,
        )?;
        // 7. Bit-exact output bundle CID and fuel-profile check
        if exec.output_bundle_cid != phase.outputs.output_bundle_cid {
            return ReplayVerdict::OutputDivergence {
                phase: idx,
                expected: phase.outputs.output_bundle_cid,
                actual: exec.output_bundle_cid,
                fraud_evidence: phase.compute_verifier_receipt().cloned(),
            };
        }
        if policy.require_exact_fuel && exec.fuel_spent != phase.runtime_profile.fuel_spent {
            return ReplayVerdict::FuelProfileMismatch {
                phase: idx,
                expected: phase.runtime_profile.fuel_spent,
                actual: exec.fuel_spent,
            };
        }
        expected_prev_receipt_cid = phase_cid;
    }
    ReplayVerdict::Verified { phases_verified: archive.phases.len() }
}
```

---

## 4. Formal Reconciliation & Composition Proofs with Landed `id-caps` (`Embed` vs. `Integrate`)

`PROMPT.md` §Track G poses a central formal question:

> _"how a world's declared purity level composes when it embeds apps of different levels (the world's level is presumably the maximum — prove or refine)"_

We answer this rigorously by reconciling our landed `id-caps` implementation (`CompositionMode::{Embed, Integrate}` in `composition_purity.rs:45-242` and `PurityClass` in `world_caps/purity.rs:19-153`) with the 6-level lattice and open issue `#10405` §10.

### 4.1 The Formal Purity Product Lattice $\mathcal{L}$

Define the finite bounded lattice:
$$\mathcal{L} = (\mathcal{P}_{\text{lvl}}, \preceq_{\text{lvl}}) \times (\mathcal{P}(\mathcal{E}), \subseteq) \times (\mathcal{B}_{\text{cert}}, \preceq_{\text{cert}})$$
where:

1. $\mathcal{P}_{\text{lvl}} = \{\bot \prec L_1 \prec L_2 \prec L_3 \prec L_4 \prec L_5 \prec L_6 \prec \top\}$ is a finite total order (chain of length 8).
2. $\mathcal{E}$ is the finite universe of **Structured Effect Descriptors**: pinned dependency CIDs ($L_2$), declared journal IDs ($L_3$), graph/workspace capability scopes ($L_4$), normalized `host[:port]`+path HTTP fetch rules ($L_5$), gatherer phase specs ($L_6$), and unscoped/unknown capabilities ($\top$).
3. $\mathcal{B}_{\text{cert}} = \{\text{Certified} \prec \text{Uncertified}\}$, ordered so that `Uncertified` is _higher_ (less pure / more risky).
4. **Canonical Normalization (Fail-Closed Closure $\nu : \mathcal{L} \to \mathcal{L}$):**
   $$\nu(L, E, C) = \begin{cases} (\top,\ E \cup \{\langle\text{unknown}\rangle\},\ \text{Uncertified}) & \text{if } C = \text{Uncertified} \lor \exists e \in E : \text{min\_level}(e) = \top \\ (\max(L,\ \max_{e \in E} \text{min\_level}(e)),\ E,\ \text{Certified}) & \text{otherwise} \end{cases}$$

**Proposition (Lattice Laws):** On the normalized sublattice $\mathcal{L}_\nu = \nu(\mathcal{L})$, define the partial order $(L_1, E_1, C_1) \sqsubseteq (L_2, E_2, C_2) \iff L_1 \preceq_{\text{lvl}} L_2 \land E_1 \subseteq E_2 \land C_1 \preceq_{\text{cert}} C_2$, and the join operator:
$$\Pi_A \sqcup \Pi_B = \nu\big(\max(L_A, L_B),\ E_A \cup E_B,\ C_A \lor_{\text{risk}} C_B\big)$$
_(where $C_A \lor\_{\text{risk}} C_B = \text{Certified}$ iff BOTH $C_A$ and $C_B$ are `Certified`, i.e., `certified_A && certified_B`, matching `CapabilityProfile::upsert` at `composition_purity.rs:163-169`!)._
Because $(\mathcal{P}_{\text{lvl}}, \max)$, $(\mathcal{P}(\mathcal{E}), \cup)$, and $(\mathcal{B}_{\text{cert}}, \lor_{\text{risk}})$ are each finite bounded join-semilattices and $\nu$ is an extensive, idempotent, monotone closure operator ($\nu(\nu(x)) = \nu(x)$ and $x \sqsubseteq y \implies \nu(x) \sqsubseteq \nu(y)$), $(\mathcal{L}_\nu, \sqsubseteq, \sqcup, \bot_{\mathcal{L}}, \top_{\mathcal{L}})$ is a **complete finite lattice**: $\sqcup$ is associative, commutative, and idempotent. Therefore, the purity of any multi-component composition is **strictly independent of evaluation or import order**. $\blacksquare$

### 4.2 Theorem 1: Soundness & Minimality of Join Under `Integrate` ($A \bowtie B$)

> **Theorem 1 (`Integrate` Composition):** Let components $A$ and $B$ compose under `CompositionMode::Integrate` ($A \bowtie B$: direct function invocation, compile-in library import, shared IPC channel `ipc.call`/`ipc.subscribe`, shared linear/host state, or direct external MCP tool call). Then the effective purity of the integrated unit MUST satisfy:
> $$\Pi_{\text{eff}}(A \bowtie B) \sqsupseteq \Pi(A) \sqcup \Pi(B) = \nu\big(\max(L_A, L_B),\ E_A \cup E_B,\ C_A \land C_B\big)$$
> Moreover, if the `Integrate` link grants **unscoped dynamic targeting** (e.g., calling an arbitrary user-supplied world ID or arbitrary external MCP server per `#10405` §10), then $\Pi_{\text{eff}}(A \bowtie B) = \top_{\mathcal{L}}$.

**Proof (by contradiction on every level transition and effect boundary):**

1. _Suppose for contradiction_ that $A \bowtie B$ could be validly certified at some strict lower bound $(L', E', C') \sqsubset \Pi(A) \sqcup \Pi(B)$.
2. **Case 1 — Level Violation ($L' \prec \max(L_A, L_B)$):** Without loss of generality assume $L_A \prec L_B$ and $L' \prec L_B$. Because `Integrate` permits $A$ to directly invoke $B$ and observe $B$'s return values (and lets $B$ exercise its granted capabilities during $A$'s execution, `composition_purity.rs:442-448`), construct the concrete counterexample for each level gap:
   - _$L' = L_1, L_B = L_2$:_ $A$ invokes $B$, which reads pinned blob $d \in D_B$; $A$'s output now depends on external dependency $d \notin \text{input}(A)$, violating $L_1$'s $f(\text{input}) \to \text{output}$ contract (two nodes lacking $d$ cannot evaluate $A$).
   - _$L' \preceq L_2, L_B = L_3$:_ $A$ invokes $B$, which appends to journal $J$ or reads `random.u64`; re-running $A$ with identical `(input, deps)` produces different outputs and mutates $J$, violating $L_2$'s referential transparency.
   - _$L' \preceq L_3, L_B = L_4$:_ $A$ invokes $B$, which reads live mutable graph key `kv.get("k")`; replaying $A$ from $A$'s journal alone fails whenever an external writer mutates `"k"`, violating $L_3$'s journal-only reproducibility.
   - _$L' \preceq L_4, L_B = L_5$:_ $A$ invokes $B$, which calls `http.fetch("https://api.weather.gov/...")`; $A$'s execution emits network packets outside the ID graph and varies with external weather servers, violating $L_4$'s graph-containment invariant.
   - _$L' \preceq L_5, L_B = L_6$:_ $A$ invokes $B$'s outer gatherer shell, acquiring open-world gathering/prompting effects outside $A$'s declared fetch allowlist.
   - _$L' \prec \top, L_B = \top$:_ $B$ holds unscoped/uncertified authority (`<unknown>` or arbitrary `net.connect`), breaking every containment invariant of $L_1..L_6$.
3. **Case 2 — Effect Set Violation ($E' \subsetneq E_A \cup E_B$):** Suppose $e \in E_B \setminus E'$. E.g., $A$ is `L5` allowing `api.weather.gov` and $B$ is `L5` allowing `api.news.org`, and $A \bowtie B$ omits `api.news.org`. Then $A \bowtie B$ can fetch `api.news.org` without disclosing it to the user/operator—a direct violation of `library_gate.rs` Check 2 (`transitive_requirements ⊆ world_requested`) and `cap_diff.rs` pre-flight disclosure.
4. **Case 3 — Certification Violation ($C' = \text{Certified}$ while $C_B = \text{Uncertified}$):** If $B$ contains an R4 dynamic capability string (`<unknown>`), $B$'s reachable capability set is statically unbounded; certifying $A \bowtie B$ would falsely claim a complete capability bound.
5. **Case 4 — Transitive Closure & Unscoped World Targeting (`#10405` §10):** By associativity and idempotence of $\sqcup$, for any `Integrate` dependency graph $G = (V, E_{\bowtie})$, the effective purity of any node $u$ is $\bigsqcup_{v \in \text{Reach}_G(u)} \Pi(v)$. If any edge allows targeting an unbounded set of worlds $W_{\text{any}}$ whose memberships are not fixed at admission time, $\bigsqcup_{w \in W_{\text{any}}} \Pi(w) = \top_{\mathcal{L}}$.
6. **Minimality:** Conversely, when $A \bowtie B$ uses no capabilities beyond $E_A \cup E_B$, both sides are certified, and `library_gate` admits $E_A \cup E_B$, the upper bound $\Pi(A) \sqcup \Pi(B)$ is tight: every capability exercised by $A \bowtie B$ lies in $E_A \cup E_B$ and is admissible at $\max(L_A, L_B)$. $\blacksquare$

### 4.3 Theorem 2: Refutation of Naive `max` AND Naive Isolation Under `Embed` ($A \triangleright B$)

Now consider `CompositionMode::Embed` ($A \triangleright B$), exemplified by ID's pure recursive workspace meta-app `pkgs/id/apps/layout/app.toml` ($L_1$, permissions `["layout.self"]`, `default_composition_mode = "embed"`) hosting an `irc` pane ($L_4$) and an `html-viewer` pane ($L_5$).

#### Part A — Why Naive $\max(L_A, L_B)$ Is Too Coarse (Non-Interference Proof)

Under strict host-enforced `Embed` (`composition_purity.rs:217-226, 285-303, 435-441`):

- $A$ and $B$ execute in **disjoint Wasmtime `Store`s** (or disjoint browser `WebAssembly.Instance`s + Shadow DOM roots in `roc-web-wasm/web/embed.mjs`) with **disjoint `CapLedger`s** (`CompositionLedgers::Isolated`).
- $A$ holds ONLY opaque handles `{ slot_id, session_id, app_id, rect }` (`composition_purity.rs:9-10`) and receives zero return data from $B$.
- Any direct cross-boundary call fails closed with `ISOLATION_BOUNDARY_VIOLATION` (`composition_purity.rs:40, 292-300`).
- User input directed to $B$'s viewport is routed directly by the **host shell** to $B$'s `Store`, never passing through $A$'s `update` function.

**Claim (Non-Interference of Isolated `Embed`):** Let $\sigma_B, \sigma'_B$ be any two distinct executions of embedded child $B$ with arbitrary differing external fetch responses, graph mutations, or journal entries, while holding $A$'s own input sequence $I_A$ (viewport resizes, split/tab layout commands, opaque `slot_id` bindings) identical. Then $A$'s observable outputs `(view_A, layout_A, records_A, snapshot_A)` under $(I_A, \sigma_B)$ and $(I_A, \sigma'_B)$ are **bit-identical**.

**Proof:** In the operational semantics of `CompositionLedgers::Isolated`, the host transition function for $A$ takes signature $\delta_A(M_A, \text{ev}_A) \to (M'_A, \text{out}_A)$ where neither $M_A$ nor $\text{ev}_A$ contains any byte derived from $M_B$, $\text{out}_B$, or $B$'s `CapLedger` responses. By induction on the length of $I_A$, $M_A^{(t)}$ and $\text{out}_A^{(t)}$ are invariant with respect to $\sigma_B$. $\blacksquare$

**Consequence:** Assigning the single scalar $\max(L_A, L_B) = L_5$ to the host app $A$ (`layout`) is **strictly too coarse**:

1. It falsely tells security auditors and clients that `layout` itself has `http.fetch` or can bridge `irc` chat logs to `html-viewer`'s network endpoint (conflating `Embed` with a confused deputy, Hardy 1988!).
2. It destroys `L1` content-ID memoization and `platform-pure.roc` execution for `layout`'s own state transitions!

#### Part B — Why Naive Unconditional Isolation Is Unsound (The 4 Exact `Embed` Breach Conditions)

Conversely, treating `Embed` as _unconditionally_ preserving $\Pi_{\text{self}}(A) = L_A$ is **unsound** whenever ANY of four concrete information/authority channels (corresponding to Lampson 1973's storage, legitimate, and covert channels) crosses the slot boundary:

| #      | Breach Condition                                         | Lampson Channel Class       | Concrete Counterexample in ID                                                                                                                                                                                                                              | Mandatory Formal Escalation Rule                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------ | -------------------------------------------------------- | --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **B1** | **Shared Writable Storage/Journal Channel**              | Storage Channel             | Host app $A$ and embedded child $B$ both hold access to the same mutable Track B journal, same `kv.*` namespace, or shared device clipboard (`clipboard.read` + `clipboard.write`). $B$ writes fetched external data to KV/clipboard; $A$ reads it!        | Non-interference fails; the composition MUST escalate to `Integrate` join on the shared channel: $\Pi_{\text{self}}(A) \leftarrow \Pi_{\text{self}}(A) \sqcup \Pi_{\text{channel}}(B)$.                                                                                                                                                                                                                                                                       |
| **B2** | **Tier 1–3 Layout Introspection or Child-Metadata Read** | Legitimate Channel          | Host app $A$ requests `layout.inspect.page` (Tier 1), `layout.inspect.pages` (Tier 2), or `layout.inspect.background` (Tier 3), OR reads child-controlled dynamic strings (`tab.badge`, `title`, `app_result` summaries) influenced by $B$'s impure state. | $A$'s inputs now depend on ambient child/workspace state! $\Pi_{\text{self}}(A)$ MUST be $\succeq L_4$ (`AmbientRead`), NEVER `L1`. _(Tier 0 `layout.self` reads ONLY $A$'s own geometry/tree passed to `layout(model, w, h)` and does NOT trigger B2.)_                                                                                                                                                                                                      |
| **B3** | **Cross-Slot Payload Proxying**                          | Legitimate / Bridge Channel | Host app $A$ intercepts user keystrokes/paste/drag payloads meant for $B_1$ or routes data from $B_1$ into $B_2$ through $A$'s `update` loop (instead of the trusted host shell routing directly to the focused `Store`).                                  | $A$ acts as a `CrossAppBridge`; MUST be classified as `Integrate` ($A \bowtie B_1 \bowtie B_2$), not `Embed`.                                                                                                                                                                                                                                                                                                                                                 |
| **B4** | **Unisolated Resource / Timing Contention**              | Covert Timing Channel       | $B$ shares a single Wasmtime `Store` fuel budget or linear-memory pool with $A$ (or triggers synchronous unpaced resize callbacks into $A$ on every child frame), allowing $B$ to encode external bits into $A$'s OOM traps or timing.                     | **Mitigation:** Host MUST enforce separate `StoreLimits` + independent `GuestBurnPermit` per embedded slot (`sandbox.rs:155-236`, `#15577`) and host-paced resize debouncing. _Honest limitation:_ microarchitectural CPU cache/branch-predictor timing covert channels are outside intra-process Wasm confinement and require OS process isolation (`id-platform` companion process, Track D `IDEA-0448`) when strong covert-channel resistance is required. |

#### Part C — The Refined Dual-Vector World Purity Contract

Combining Theorem 1 and Theorem 2 (Parts A & B) yields the **refined composition law** for ID worlds and workspaces:

> **Definition (Dual-Vector World Purity Contract):** Every app or composite world $W$ carries an ordered pair in $\mathcal{L}_\nu \times \mathcal{L}_\nu$:
> $$\vec{\Pi}(W) = \Big(\Pi_{\text{self}}(W),\ \Pi_{\text{envelope}}(W)\Big) \quad \text{with invariant } \Pi_{\text{self}}(W) \sqsubseteq \Pi_{\text{envelope}}(W)$$
> computed recursively over its composition tree as follows:
>
> 1. **Leaf App $A$:** $\Pi_{\text{self}}(A) = \Pi_{\text{envelope}}(A) = \nu(L_A, E_A, C_A)$.
> 2. **Integrate ($A \bowtie B$):**
>    $$\Pi_{\text{self}}(A \bowtie B) = \Pi_{\text{self}}(A) \sqcup \Pi_{\text{self}}(B), \qquad \Pi_{\text{envelope}}(A \bowtie B) = \Pi_{\text{envelope}}(A) \sqcup \Pi_{\text{envelope}}(B)$$
> 3. **Strict Non-Interfering Embed ($A \triangleright B$, passing B1–B4 checks):**
>    $$\Pi_{\text{self}}(A \triangleright B) = \Pi_{\text{self}}(A), \qquad \Pi_{\text{envelope}}(A \triangleright B) = \Pi_{\text{envelope}}(A) \sqcup \Pi_{\text{envelope}}(B)$$
> 4. **Breached Embed ($A \triangleright\_{\text{breach}} B$, violating B1, B2, or B3):** Automatically degrades to Rule 2 (`Integrate`) or fails admission if $A$ declared a level strictly below the escalated self-purity!
> 5. **Level 6 Gatherer Pipeline ($S \triangleright\_{\text{pcap}} \{K_0, \dots, K\_{N-1}\}$):**
>    - Each compute phase kernel $K_k$ retains its strict isolated purity $\Pi_{\text{phase}}(K_k) \preceq L_2$ (enabling `L1`/`L2` offline replay and content-ID memoization across the frozen `ID-PCAP-v1` capture boundary, because zero live callbacks cross from $K_k$ back to shell $S$ during compute!).
>    - The pipeline's outer shell and envelope carry $\Pi_{\text{envelope}}(\text{Pipeline}) = \nu(L_6,\ E_{\text{gather}}(S) \cup \bigcup_k E(K_k),\ C_S \land \bigwedge_k C_{K_k})$.

**Operational Meaning of the Two Components (Why Both Are Essential):**

- **$\Pi\_{\text{self}}(W)$** answers: _"What can the outer shell/app code itself do? Can it exfiltrate child data? Can its own transitions run on `platform-pure.roc` and be memoized at `L1`/`L2`?"_
- **$\Pi\_{\text{envelope}}(W)$** answers: _"What is the total risk/authority surface of this workspace session for a connecting user (`cap_diff.rs` / `#12921`) or an operator hosting policy (e.g., an air-gapped server admitting only $\Pi\_{\text{envelope}} \preceq L_3$), and can the entire workspace be replayed offline?"_

**Worked Example — Default Workspace (`layout` embedding `chess`, `irc`, and `weather`):**

| Component        | Mode    | $\Pi_{\text{self}}$                             | $\Pi_{\text{envelope}}$                                     | What Clients & Operators See                                                                                            |
| ---------------- | ------- | ----------------------------------------------- | ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `layout` (shell) | root    | `(L1, {layout.self, embed.slot}, Cert)`         | `(L5, {journal:chess, chat.*, http:api.weather.gov}, Cert)` | **Shell badge:** `Pure L1 (isolated — cannot read panes)`. **Workspace envelope:** `L5 FetchImpure (3 embedded panes)`. |
| └─ `chess`       | `Embed` | `(L3, {journal:chess, players}, Cert)`          | `(L3, {journal:chess, players}, Cert)`                      | Replayable offline match; isolated `CapLedger`.                                                                         |
| └─ `irc`         | `Embed` | `(L4, {chat.say, chat.history, players}, Cert)` | `(L4, {chat.say, chat.history, players}, Cert)`             | Graph-contained; zero outbound HTTP.                                                                                    |
| └─ `weather`     | `Embed` | `(L5, {http.fetch:api.weather.gov}, Cert)`      | `(L5, {http.fetch:api.weather.gov}, Cert)`                  | Scoped fetch; cannot read `irc` or `chess` memory.                                                                      |

### 4.4 Exhaustive 58-Provider Mapping & Backward-Compatible Migration Path for `id-caps`

Every one of the **58 production providers** verified in `pkgs/id/crates/id-caps/src/world_caps/{catalog,client}.rs` and `purity.rs` maps deterministically to its **minimum certified `PurityLevel`**:

| Minimum `PurityLevel`         |                  Count | Shipped Production Providers (`catalog.rs` + `client.rs`) + Proposed Track B/C/G Providers                                                                                                                                                                                                                                                                                                                                                                           | Current `world_caps/purity.rs` `ImpurityKind`                                                                                              |
| ----------------------------- | ---------------------: | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| **`L1Pure`**                  |                 **14** | `Key`, `Screen`, `RocJson`, `RocGrid`, `RocCap` _(module only; zero runtime requests)_, `RocText`, `Term`, `Ui`, `Line`, `LayoutPure`, `Qr`, `Pdf`, `layout.self`, `embed.slot`                                                                                                                                                                                                                                                                                      | `PurityClass::Pure`                                                                                                                        |
| **`L2ReproducibleWithDeps`**  |  **0** _(+1 proposed)_ | _(Proposed)_ `dep.read` (immutable content-addressed pinned blob/snapshot/library read by declared digest)                                                                                                                                                                                                                                                                                                                                                           | _(New)_ `ImpurityKind::PinnedDepRead`                                                                                                      |
| **`L3JournalPure`**           | **10** _(+2 proposed)_ | `time.now`, `time.tick`, `random.u64`, `players`, `players.list`, `world.info`, `device.info`, `form.present`, `form.cancel`, `form.result` _(all strictly journal-recorded before guest `update`)_; _(Proposed)_ `journal.read`, `journal.append`                                                                                                                                                                                                                   | `Nondeterministic`, `AmbientRead`, `ExternalIo` _(only when journal-mediated)_                                                             |
| **`L4GraphContained`**        | **24** _(+3 proposed)_ | `records.read`, `kv.get`, `kv.set`, `kv.delete`, `blob.get`, `blob.put`, `blob.delete`, `chat.say`, `chat.history`, `stream.post`, `schedule.at`, `schedule.cancel`, `notify`, `fs.sandbox.read`, `fs.sandbox.write`, `clipboard.read`, `clipboard.write`, `layout.inspect.page`, `layout.inspect.pages`, `layout.inspect.background`, `ipc.call`, `ipc.subscribe`, `layout.integrate`, `portal.send`; _(Proposed)_ `graph.query`, `graph.subscribe`, `graph.mutate` | `AmbientRead`, `StateWrite`, `ExternalIo` (`notify` = durable world event per `roc.md:50`), `CrossAppBridge` _(when target $\preceq L_4$)_ |
| **`L5FetchImpure`**           |  **1** _(+2 proposed)_ | `http.fetch` _(ONLY with non-empty `[[purity.fetch_allow]]` exact host allowlist)_; _(Proposed)_ `gemini.fetch`, `gopher.fetch` _(allowlisted)_                                                                                                                                                                                                                                                                                                                      | `ExternalIo`                                                                                                                               |
| **`L6GathererPipeline`**      |  **0** _(+2 proposed)_ | _(Proposed)_ `phase.capture.seal`, `phase.kernel.invoke` _(host-orchestrated split boundary)_                                                                                                                                                                                                                                                                                                                                                                        | _(New)_ `ImpurityKind::GathererPhaseOrchestration`                                                                                         |
| **`UnscopedImpure` ($\top$)** |                  **9** | `loc.position`, `loc.watch`, `speech.transcribe`, `speech.capture`, `speech.synthesize`, `client.file.read`, `client.notify`, `net.connect`, `exec.python` + `"*"` + `<unknown>` + `RegistryProbe` + unregistered names + unscoped `http.fetch` + external MCP (`#10405` §10) + `portal.send` to unscoped world                                                                                                                                                      | `AmbientRead`, `ExternalIo`, `Unknown`                                                                                                     |

_(Exact bijection across all 58 shipped production providers in `catalog.rs` + `client.rs`: $14\ (L_1) + 0\ (L_2) + 10\ (L_3) + 24\ (L_4) + 1\ (L_5) + 0\ (L_6) + 9\ (\top) = \mathbf{58}$. Note that `clipboard.read`/`clipboard.write` represent device-local workspace state: an operator policy may optionally classify them at $\top$ on multi-tenant hosts, and any `Embed` host sharing clipboard access with a child triggers Breach B1.)_

**Backward-Compatible Rust Migration Plan (`pkgs/id/crates/id-caps/`):**

1. **`world_caps/purity.rs`:** Add `pub enum PurityLevel { L1Pure, L2ReproducibleWithDeps, L3JournalPure, L4GraphContained, L5FetchImpure, L6GathererPipeline, UnscopedImpure }` deriving `PartialOrd, Ord`. Keep `PurityClass` and `ImpurityKind` untouched for callers; add `ProviderManifest::min_purity_level(&self) -> PurityLevel` and `PurityLevel::to_legacy_class(self) -> PurityClass` (`L1Pure => Pure`, all others `=> Impure(...)`).
2. **`used_caps.rs`:** Extend `PurityPartition` with `pub derived_level: PurityLevel` (computed as `max` of `registry.min_purity_level(name)` over `self.used`, forced to `UnscopedImpure` whenever `!self.certified`). Existing `certified_pure` remains `self.certified && derived_level == PurityLevel::L1Pure`.
3. **`composition_purity.rs`:** Add `pub struct WorldPurityVector { pub self_level: PurityLevel, pub envelope_level: PurityLevel, pub self_profile: CapabilityProfile, pub envelope_profile: CapabilityProfile, pub breach_reasons: Vec<EmbedBreach> }`. Keep `evaluate()` returning `CompositionOutcome` with additive fields `self_level`, `envelope_level`, and `embed_breaches`, plus a new `evaluate_dual_vector(...)` checking B1–B3 breach conditions!
4. **`ceiling_audit.rs`:** Add `CeilingAuditFinding::PurityLevelExceedsDeclaration { name, declared, derived }` and `CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { name, min_level }` so D7 standing audits immediately flag accidental purity regressions.
5. **`app_manifest.rs`:** Accept both legacy `purity = "pure" | "impure"` and new `purity_level = "pure" | ... | "gatherer_pipeline"` (rejecting conflicting simultaneous values at parse time!).

---

## 5. Cross-Cutting: Content-ID Memoization & Embed / Reuse / Remix / Transpose

### 5.1 Content-ID Memoization & Caching Across Levels L1–L6

ID already ships a production BLAKE3 content-addressed compile cache in `pkgs/id/crates/id-worlds/src/world_cache.rs:64-260` featuring domain tags, length-prefixed canonical inputs, `CacheScope::{Author, Server, Public}`, **double-build determinism proof gating**, and **re-verify-on-hit** integrity checks. Extending this exact architecture to **runtime execution memoization (`RuntimeMemoCache`)** unlocks massive scale efficiency without sacrificing zero-trust verification.

#### Exact Canonical Cache Key & Invalidation Contract per Level

Every key uses `BLAKE3` with length-prefixed (`u64::to_le_bytes`) components and distinct domain tags so keys from different levels or from `world_cache.rs` can **never collide**:

| Level                         | Domain Tag               | Exact Key Components                                                                                                                                                                                                            | Validity / Eviction Conditions                                                                                                                                                                                      | Early Cutoff / Reuse Power                                                                                                                                                                                                                        |
| ----------------------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`L1 Pure`**                 | `b"id-memo-l1-v1\0"`     | `code_cid`, `runtime_profile_id`, `entry_point`, `input_cid`, `salt`                                                                                                                                                            | Valid iff `entry.outcome == Ok && entry.fuel_spent <= caller_fuel_limit` **OR** `entry.outcome == OutOfFuel && caller_fuel_limit <= entry.fuel_limit`. Never expires while `runtime_profile_id` & `salt` are valid. | **Global cross-user, cross-node reuse** for pure transforms (`qr`, `id-pdf`, `layout` calc, pure `L6` phases).                                                                                                                                    |
| **`L2 ReproducibleWithDeps`** | `b"id-memo-l2-v1\0"`     | `code_cid`, `runtime_profile_id`, `entry_point`, `input_cid`, `dep_closure_cid`, `salt`                                                                                                                                         | Same deterministic fuel check as `L1`. Invalidated only if `runtime_profile_id` or `salt` is revoked.                                                                                                               | **Nix CA-derivation early cutoff:** if an upstream dep rebuilds to the exact same `dep_cid`, all downstream `L2` computations hit cache at $O(1)$!                                                                                                |
| **`L3 JournalPure`**          | `b"id-memo-l3-v1\0"`     | `code_cid`, `runtime_profile_id`, `starting_id`, `latest_id_checkpoint`, `journal_merkle_tip`, `salt`                                                                                                                           | Valid for any replay prefix reaching `(starting_id, latest_id_checkpoint)` with matching hash-chain tip.                                                                                                            | **Prefix checkpoint memoization:** joining a 100,000-event world (`scale.md:32`, 89.34 MiB recovery HWM) loads the nearest verified checkpoint at seq `99,968` and replays only 32 tail events! Powers instant `IDEA-0456` time-travel scrubbing. |
| **`L4 GraphContained`**       | `b"id-memo-l4-v1\0"`     | `code_cid`, `viewer_cap_scope_hash`, `read_set_causal_cut_cid`, `query_cid`                                                                                                                                                     | **Strictly scoped to authorized `viewer_cap_scope_hash`!** Invalidated on any write intersecting `read_set_causal_cut_cid` OR any B02/grant revocation for that viewer.                                             | Prevents redundant graph projection rebuilds across repeated reads while strictly upholding B18 derived-visibility isolation (`research-contracts.md:11`, `lifecycle.md:70`).                                                                     |
| **`L5 FetchImpure`**          | `b"id-memo-l5-v1\0"`     | Two-tier split:<br>(a) Fetch cache: `b"id-fetch-v1\0" \|\| allow_rule_hash \|\| normalized_url`<br>(b) Compute cache: `b"id-memo-l5-v1\0" \|\| code_cid \|\| runtime_profile_id \|\| input_cid \|\| sorted_fetch_response_cids` | Tier (a) obeys `freshness_ttl_secs` / HTTP `ETag`/`Cache-Control` (scoped to tenant if authenticated). Tier (b) is **pure** and immortal once fetch responses are hashed!                                           | Even when a 15-minute TTL expires and `api.weather.gov` returns unchanged forecast bytes (same `response_cid`), Tier (b) **hits cache with zero Wasm compute**!                                                                                   |
| **`L6 GathererPipeline`**     | Per-phase `L1`/`L2` tags | For each phase $k$: exact `L1` or `L2` key over `(phase.kernel.module_cid, runtime_profile_id, phase.inputs.input_bundle_cid, phase.dep_closure_cid)`                                                                           | Identical to `L1`/`L2` per phase; outer gather step is NOT memoized beyond its own `L4`/`L5` fetch policies.                                                                                                        | **Multi-phase early cutoff:** if Phase 0 gathers fresh data that normalizes to the same `input_bundle_cid` for Phase 1, Phases $1..N$ short-circuit directly from CAS!                                                                            |

> **Deterministic Fuel Sharing vs. REAPI v2 Timeout-in-Key:** In Bazel REAPI v2 (`remote_execution.proto:704-715`), `timeout` MUST be hashed into `Action` because wall-clock time is non-deterministic—forcing cache misses whenever two callers choose different timeouts. Because Wasmtime `consume_fuel(true)` + `memory_init_cow(false)` makes `fuel_spent` a deterministic integer function of `(code_cid, runtime_profile_id, input_cid)`, ID omits `fuel_limit` from the cache key and records `fuel_spent` inside `MemoEntry` instead: any caller with `caller_fuel_limit >= entry.fuel_spent` safely gets a cache hit, while a caller with `caller_fuel_limit < entry.fuel_spent` deterministically receives `OutOfFuel` without hiding under-budgeted limits!

#### Cache Poisoning & Existence-Probe Defense (`IDEA-0006` + `IDEA-0016` + B18)

1. **Local Disk Integrity:** Every cache hit re-hashes output bytes via BLAKE3 before returning (identical to `world_cache.rs:41-43`, incrementing `corrupt_evictions` on mismatch).
2. **Untrusted Peer / Multi-Tenant Hub Sharing — Three Verification Postures:**
   - **`AlwaysReconstruct` (Zero-Trust Default for High-Stakes / Untrusted Peers):** Used for match attestation (`IDEA-0310`), currency/supply audits (`research-contracts.md:7`), and unknown P2P peers. Untrusted memo entries are advisory hints only; admission requires local reconstruction (`IDEA-0006`).
   - **`TrustedBuilderWithSpotCheck` (Hub / Community Cache Scaling):** Shared `MemoEntry` items MUST carry a B19/Ed25519 **Signed Execution Receipt** (`IDEA-0016`) from an operator-allowlisted builder key + double-build determinism proof (`world_cache.rs:35-39`). Consumers probabilistically **spot-check** $p\%$ (e.g., $1\%–5\%$, configurable) of hits asynchronously by local reconstruction; any discrepancy produces a cryptographic fraud proof triggering immediate B02/B28 builder key quarantine and cache `salt` rotation!
   - **`QuorumKofN` (Federated P2P Shared Compute):** Accept a remote result only when $k$ distinct B05-bound peers independently sign identical `output_cid` receipts for the same key.
3. **Private-Scope Side-Channel Defense:** Entries under `CacheScope::Author` or B18 private visibility MUST key-partition by `(tenant_scope_id, viewer_cap_scope_hash)` (or encrypt values with scope keys) so an unauthorized caller cannot infer whether another user already ran a private input by probing cache hit timing (`research-authority.md:26`, `lifecycle.md:70`).

### 5.2 Formal Operational Semantics: Embed, Reuse, Remix, and Transpose

| Operation        | Formal Relation                                                                                                                         | Purity & Capability Transition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Provenance & Trust Rules                                                                                                                                                                                                                                                                                                                                                   | Concrete Enforcement Surface                                                                                                                |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Embed**     | $A \triangleright B$ (host slot hosting child app)                                                                                      | Dual-Vector: $\Pi_{\text{self}}(A \triangleright B) = \Pi_{\text{self}}(A)$ (iff B1–B4 hold); $\Pi_{\text{envelope}} = \Pi_{\text{envelope}}(A) \sqcup \Pi_{\text{envelope}}(B)$. Isolated `CapLedger` & Wasmtime `Store`.                                                                                                                                                                                                                                                                                                                            | Each slot keeps its own author key, publisher trust, and remembered capability baseline (`cap_baseline.rs`). Direct IPC fails with `ISOLATION_BOUNDARY_VIOLATION`.                                                                                                                                                                                                         | `composition_purity.rs`, `embed.mjs` `<roc-wasm-app>` + Shadow DOM, `id-tui-shell/src/world_mux.rs`, `id-core/src/layout.rs`.               |
| **2. Reuse**     | $A \bowtie_{\text{lib}} L$ (compile-in or pinned library import)                                                                        | `Integrate` join: $\Pi_{\text{self}}(A \bowtie L) = \Pi_{\text{self}}(A) \sqcup \Pi(L)$. An `L1`/`L2` pure library compiles into ANY world cleanly (`library_gate.rs:489`); an `L3+` library is refused unless $A$ explicitly declares $\ge L_L$ and requests all transitive caps.                                                                                                                                                                                                                                                                    | Resolved closure pinned by manifest BLAKE3 hashes (`ResolutionRecord.closure`); `require_checked = true` refuses unverified URL bytes (`library_gate.rs:351`).                                                                                                                                                                                                             | `library_gate.rs`, `library_resolution.rs`, `library_manifest.rs`, `composition_purity::check_integrated_import`.                           |
| **3. Remix**     | $A' = \text{Fork}(A, \Delta)$ (code/asset derivation)                                                                                   | Recomputed from scratch on $A'$'s whole source closure via `used_caps` + `library_gate`. Purity may stay equal, narrow (e.g., stripping `http.fetch`: `L5 -> L1`), or widen (`L1 -> L5`).                                                                                                                                                                                                                                                                                                                                                             | **Mandatory structural attribution:** appends $A$'s `ProgramIdentity` to `BundleManifest.lineage` (`program_bundle.rs:144-146`, max depth 256) and emits a graph `derives-from` edge (`IDEA-0450`). **Zero trust inheritance (`lifecycle.md:46`):** remixer MUST sign with their own Ed25519 key; users' remembered capability baselines for $A$ NEVER carry over to $A'$. | `program_bundle.rs`, `cap_diff.rs` (`#12921` delta UX), `research-provenance.md` license taxonomy (`#5977`).                                |
| **4. Transpose** | $A_{P_1} \leftrightarrow A_{P_2}$ (cross-platform execution: Web / TUI / HTML / Gemini / Gopher / Stdio / Fantasy Console / Bevy-Kitty) | **Core Purity Invariance:** For portable core logic (`Ui.roc`/`Screen`/`Line`), $\Pi_{\text{core}}(A_{P_1}) = \Pi_{\text{core}}(A_{P_2})$ and authoritative `records`/`snapshot` MUST be bit-identical across platforms. **Honest Specialization (`IDEA-0447`):** When platform $P_2$ adds a declared specialization (e.g., per-app local folder write on desktop), compute **per-platform effective purity** $\Pi(A, P) = \Pi_{\text{core}}(A) \sqcup \Pi_{\text{spec}}(A, P)$ and disclose BOTH portable baseline and platform delta at pre-flight! | Platform shims (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) bind the same core `module_cid`/`source_closure_hash`. Clients connecting over a non-specialized platform (e.g., Gemini) see explicitly: _"This world runs at L3 on Gemini, and adds L4 local-folder specialization on Desktop."_                                                                    | `app_manifest.rs` `[platforms]`, Track D specialization & capability-expression pre-flight (`IDEA-0446`, `IDEA-0447`), `shell_contract.rs`. |

---

## 6. Heavy-Use Scale + Local-First P2P Architecture (`PROMPT.md` §0)

Every mechanism in Track G is designed to operate seamlessly across both extremes of ID's deployment invariant—**zero central infrastructure** for local-first P2P peers AND **multi-terabyte, thousands-of-concurrent-users** scale for community hubs and central deployments—without changing a single line of app code (`IDEA-0021` peer/hosted equivalence):

### 6.1 Dual-Shape Deployment Matrix

| Capability                             | Local-First P2P (Laptop + Friend via iroh Ticket, `IDEA-0455`)                                                                                                                                                                                                                     | Heavy-Use Hub / Central Deployment (100s–1,000s Users, Multi-TB)                                                                                                                                                                                                                                                                                                                                                    | Invariant Preserved Across Shapes                                                                                             |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **Purity Certification & Admission**   | Runs 100% locally inside `id-cli`/`id-worlds` (`used_caps` + `library_gate` + `StrictV1` Wasmtime); zero network calls required.                                                                                                                                                   | Runs once at bundle publish/compile time; signed certification receipts stored alongside module in shared CAS.                                                                                                                                                                                                                                                                                                      | Same deterministic `id-caps` verdict on every node (`IDEA-0021`).                                                             |
| **Content-ID Memoization (`L1`–`L6`)** | Node-local `redb` index + local `iroh-blobs` CAS (default 2 GiB LRU, `world_cache.rs:65`). Two friends exchange `MemoEntry` receipts + BLAKE3 Bao-verified blobs directly over iroh with zero central server; default verification posture: `AlwaysReconstruct` or peer-key trust. | 3-tier hierarchy: **L0** in-process compiled Wasm LRU (`sandbox.rs:145`) → **L1** NVMe `WorldCache` → **L2** multi-TB S3/R2/Parquet CAS (Track B `IDEA-0444`) + NATS/Redpanda invalidation bus (`IDEA-0443`) + **Singleflight deduplication** (1,000 concurrent users requesting the same `L1`/`L2`/`L6-phase` key execute once and fan out verified output!). Verification posture: `TrustedBuilderWithSpotCheck`. | Identical BLAKE3 domain-separated keys; a cache hit on a hub and a local computation on a laptop produce bit-identical bytes. |
| **`L3` Journal Replay & Checkpoints**  | Friend joins by iroh ticket, streams missing signed journal entries + nearest signed checkpoint directly from host peer (`iroh-blobs`), verifies hash chain locally, and replays tail events offline.                                                                              | Periodic signed checkpoints every $K$ events (e.g., $K = 256$–$1024$) parked in shared CAS bound cold-join memory/CPU to $O(K)$ instead of full-history $O(N)$ (`scale.md:32`: 100k events took 89.34 MiB uncompacted).                                                                                                                                                                                             | Checkpoint is purely an optimization; reconstructing from `starting_id` yields the exact same state hash (`IDEA-0006`).       |
| **`L6` Phase Captures (`ID-PCAP-v1`)** | Stored locally as graph objects + `iroh-blobs` or exported as a single offline `*.idpcap` sneakernet file (`IDBUNDLE`-compatible); friend replays offline with zero internet access.                                                                                               | Large captured input/output blobs deduplicated across thousands of pipeline runs in multi-TB object storage; unchanged phase inputs short-circuit compute via CA early cutoff.                                                                                                                                                                                                                                      | Same `ID-PCAP-v1` canonical format and offline verifier everywhere.                                                           |

### 6.2 Mandatory Measurement & Benchmark Plan (_"Benchmarks or It Didn't Happen"_)

No performance overhead or cache speedup claim is accepted without empirical measurements in `pkgs/id/benches/world_bench.rs` (extending the methodology established in `pkgs/id/book/research/scale.md` and `#5685`):

1. **B-G1 — `DeterminismProfile::StrictV1` Overhead Matrix (x86-64 vs. ARM64):**
   - _Targets:_ Compare current `sandbox_engine()` defaults vs. `StrictV1` (`cranelift_nan_canonicalization(true)`, `wasm_relaxed_simd(false)`, `memory_init_cow(false)`) across 4 real packaged apps: integer-only (`chess`, `layout`), grid-heavy (`territory`, baseline `958,616` view fuel / `~134 µs` at 10k events in `scale.md:17`), and FP-heavy (`asteroids` / synthetic `f64` matrix benchmark).
   - _Expected result **`[Speculation]`**:_ `< 1%` overhead on integer apps (`chess`, `layout`, `territory`); `~3%–15%` CPU overhead on FP-heavy loops; **0-bit output divergence and 0-fuel divergence** between x86-64 and ARM64 fixtures.
   - _Pass Oracle:_ Exact SHA-256/BLAKE3 equality of `records`, `snapshot`, and `fuel_spent` across Linux x86-64 and ARM64 runners.
2. **B-G2 — `L1`/`L2` Singleflight & Content-ID Memoization Under 1,000 Concurrent Users:**
   - _Targets:_ Measure p50/p95/p99 latency and CPU burn for 1,000 concurrent requests hitting `qr` (`L1`) and a pinned `docs-viewer` render (`L2`) at 0%, 50%, 95%, and 99% key overlap (cold Wasmtime instantiation vs. `RuntimeMemoCache` hit + BLAKE3 re-verify + singleflight dedup).
   - _Expected result **`[Speculation]`**:_ `> 10x` latency reduction and `> 50x` CPU reduction at 95% key overlap, with bounded memory under `DEFAULT_LRU_BYTES`.
3. **B-G3 — `L3` Checkpoint Interval Sweep:**
   - _Targets:_ Replay a 100,000-event `territory`/`chess` journal with checkpoint intervals $K \in \{64, 256, 1024, 4096, \infty\}$; measure join latency, peak RSS, and CAS storage amplification (building directly on `scale.md:32`'s 89.34 MiB baseline).
4. **B-G4 — `ID-PCAP-v1` Capture, Redaction & Offline Replay Overhead:**
   - _Targets:_ 5-phase `L6` pipeline over 10 KiB, 1 MiB, and 64 MiB captured input bundles; measure BLAKE3 streaming throughput, Ed25519 receipt signing/verification cost, `scoped_replayable` AEAD overhead, and offline replay throughput.

### 6.3 Standing Long-Horizon Reflection Preview (`PROMPT.md` §0: 3m / 1y / 2y / 5y)

- **3 Months:** Authors want instant `id world doctor --purity` diagnostics telling them _exactly which single line/import_ bumped their app from `L1` to `L4`, and one-click `id world replay-capture run.idpcap` for bug reports.
- **1 Year:** Community hubs accumulate hundreds of gigabytes of shared `L1`/`L2` memo caches and `L6` captures; operators need automated LRU + pin-retention policies, probabilistic spot-check dashboards, and graceful Wasmtime major-version upgrades (running two pinned `DeterminismProfile` engines side-by-side so historical receipts still verify while new runs migrate to the newer fuel schedule).
- **2 Years:** Ecosystem remixing produces deep `L6` pipelines chaining community-authored `L1`/`L2` kernels; users want declarative **pipeline composition** (wiring App A's `L2` output CID directly into App B's `L2` input slot) and verifiable per-phase fuel/cost attribution (`IDEA-0046`).
- **5 Years:** Archival preservation becomes paramount—a 5-year-old `L6` research or governance capture (`*.idpcap`) must still replay bit-identically offline even after Roc and Wasmtime have moved several major versions forward, requiring archival preservation of the pinned Wasm bytecode + `StrictV1` interpreter/reference semantics (because core Wasm 1.0 + canonical NaNs is far longer-lived than any single native binary!).

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (`IDEA-0001..0457`)

Phase 2 aggregation should **update/enrich these existing entries in place** rather than creating duplicate IDs:

| Existing ID     | Current Status    | Concrete Refinement / Reconciliation From Track G                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --------------- | ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`IDEA-0001`** | `recorded` (T1)   | Extend requested vs. discovered-used sets to derive the 6-level `PurityLevel` (`used_caps.rs` `PurityPartition.derived_level`) and reject manifests whose declared level is lower than discovered-used. Note `#5998` is already `CLOSED` and implemented in `used_caps.rs`.                                                                                                                                                                                                 |
| **`IDEA-0006`** | `recorded` (T1)   | Explicitly encompass **runtime memoization hits** (`L1`–`L3`, `L6` phases) and **`ID-PCAP-v1` Compute Verifier Receipts** under reconstruction-is-admission, defining the `AlwaysReconstruct` / `TrustedBuilderWithSpotCheck` / `QuorumKofN` postures.                                                                                                                                                                                                                      |
| **`IDEA-0010`** | `recorded` (T1)   | Bind `DeterminismProfile::StrictV1` (`cranelift_nan_canonicalization`, `relaxed_simd_deterministic`/`wasm_relaxed_simd(false)`, `memory_init_cow(false)`, `wasm_threads(false)`, deterministic memory ceiling) into the pinned guest profile (`#5955`).                                                                                                                                                                                                                     |
| **`IDEA-0016`** | `recorded` (T1)   | Add `PhaseExecutionReceipt` and `MemoReceipt` as consumers of the single B19 receipt contract (`b19_signed_receipt.rs`, sign-time refusal, B05 key binding, `stored_unverified` prohibition).                                                                                                                                                                                                                                                                               |
| **`IDEA-0080`** | `recorded` (T3)   | Upgrade the binary pure/other library import policy (`library_gate.rs`, `library_manifest.rs`) to the 6-level lattice and Theorem 1's `Integrate` join rule (while keeping `L1`/`L2` pure libraries universally importable).                                                                                                                                                                                                                                                |
| **`IDEA-0298`** | `recorded` (T3)   | Record verified ground truth at `0625e277`: `pkgs/id/crates/id-worlds/src/sandbox.rs:153-167` (`wasmtime = "=49.0.7"`) enables `consume_fuel(true)` and non-trapping `epoch_interruption(true)` but **omits** `cranelift_nan_canonicalization(true)`, `relaxed_simd_deterministic(true)`/`wasm_relaxed_simd(false)`, and `memory_init_cow(false)`. Promote linkage to `IDEA-TG-03`.                                                                                         |
| **`IDEA-0330`** | `open-issue` (T3) | **Stale status fix for Phase 2:** Verified live via GitHub GraphQL (`2026-12-02`) that linked issue `#12640` is now **`CLOSED`**; reconcile status in Phase 2.                                                                                                                                                                                                                                                                                                              |
| **`IDEA-0449`** | `inferred` (T3)   | Bind Track B's graph-native journal contract directly to **`L3 JournalPure`** nondeterminism recording (`time.now`, `random.u64`, `players`, `form.result`) and signed periodic checkpoint memoization (`IDEA-TG-11`).                                                                                                                                                                                                                                                      |
| **`IDEA-0450`** | `inferred` (T3)   | Bind Track B's blob object model (`successor`/`derives-from`) directly to **`L2` pinned dependency closures** (`IDEA-TG-07`), **`L6` `ID-PCAP-v1` capture slots** (`IDEA-TG-02`), and **Remix structural lineage** (`IDEA-TG-10`).                                                                                                                                                                                                                                          |
| **`IDEA-0451`** | `inferred` (T3)   | **Primary Track G anchor — promote from `inferred` to `recorded` (and recommend Tier 2 programme promotion in Phase 2):** Now fully specified as the 6-level lattice + fail-closed $\top$ (`UnscopedImpure`), Dual-Vector World Purity Contract $(\Pi_{\text{self}}, \Pi_{\text{envelope}})$, 58-provider crosswalk, and `id-caps` migration plan; cross-link open issue `#10405` §10 and landed PR `#18429` (`id-caps/src/world_caps/purity.rs`, `composition_purity.rs`). |
| **`IDEA-0456`** | `inferred` (T3)   | Link time-travel debugging directly to **`L3` checkpoint memoization** (`IDEA-TG-11`) and **`L6` offline `ID-PCAP-v1` phase replay** (`IDEA-TG-02`).                                                                                                                                                                                                                                                                                                                        |

### New Candidate Inventory Entries (TOML)

```toml
[[idea]]
id = "IDEA-TG-01"
title = "6-level PurityLevel lattice and Dual-Vector World Purity Contract in id-caps"
statement = "Extend id-caps from binary PurityClass to the formal 6-level lattice (L1 pure through L6 gatherer_pipeline plus fail-closed unscoped_impure top), mapping all 58 production providers to minimum levels, computing (self_purity, envelope_purity) in composition_purity.rs, and adding purity findings to ceiling_audit.rs."
area = "capabilities"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-caps/src/world_caps/purity.rs", "pkgs/id/crates/id-caps/src/composition_purity.rs", "pkgs/id/crates/id-caps/src/ceiling_audit.rs"]
issues = [10405]
depends_on = "IDEA-0001; IDEA-0451"
unblocks = "IDEA-TG-02; IDEA-TG-04; IDEA-TG-08; IDEA-TG-09; IDEA-0060; IDEA-0447"

[[idea]]
id = "IDEA-TG-02"
title = "ID-PCAP-v1 Phase Capture and Deterministic Offline Replay Format for L6 Gatherer Pipelines"
statement = "Specify and implement ID-PCAP-v1 (both graph-native objects and portable *.idpcap archives) with BLAKE3 Merkle input/dep/output commitments, chained prev_phase_receipt_cid, B19/Ed25519 Gatherer Witness vs Compute Verifier receipts, pre-capture credential stripping, B18 scoped-replayable encryption, and zero-network offline replay verification."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs", "pkgs/id/crates/id-worlds/src/program_bundle.rs"]
depends_on = "IDEA-0006; IDEA-0016; IDEA-0449; IDEA-0450; IDEA-TG-01; IDEA-TG-03"
unblocks = "IDEA-0456; IDEA-TG-04; multi-phase gatherer apps (Track F)"

[[idea]]
id = "IDEA-TG-03"
title = "Strict Deterministic Wasmtime Profile (DeterminismProfile::StrictV1) in sandbox.rs"
statement = "Pin cranelift_nan_canonicalization(true), wasm_relaxed_simd(false) or relaxed_simd_deterministic(true), memory_init_cow(false), wasm_threads(false), and upfront deterministic memory ceilings in id-worlds/src/sandbox.rs, verified by x86-64 vs ARM64 byte- and fuel-equality conformance fixtures."
area = "worlds-and-runtime"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-worlds/src/sandbox.rs:153-167", "https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html"]
issues = [5955]
depends_on = "IDEA-0010; IDEA-0298"
unblocks = "IDEA-TG-02; IDEA-TG-04; IDEA-TG-11; IDEA-TG-12; IDEA-0310"

[[idea]]
id = "IDEA-TG-04"
title = "Content-ID runtime execution memoization cache (RuntimeMemoCache) across levels L1-L6"
statement = "Extend id-worlds/src/world_cache.rs from compile caching to domain-separated BLAKE3 runtime memoization across L1 pure calls, L2 dep-closure calls (with Nix CA early cutoff), L3 journal checkpoints, L4 B18 viewer-scoped causal cuts, L5 fetch-snapshot compute, and L6 per-phase reuse, using fuel_spent <= caller_fuel_limit sharing and singleflight deduplication."
area = "worlds-and-runtime"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-worlds/src/world_cache.rs:64-260"]
depends_on = "IDEA-TG-01; IDEA-TG-03; IDEA-0444; IDEA-0450"
unblocks = "IDEA-TG-05; IDEA-TG-12; multi-TB hub compute scaling (Track H)"

[[idea]]
id = "IDEA-TG-05"
title = "Zero-trust shared memo cache verification, spot-check auditing, and B18 probe isolation"
statement = "Bind shared hub and P2P iroh-blobs memo entries to B19/Ed25519 signed execution receipts with configurable AlwaysReconstruct, TrustedBuilderWithSpotCheck (B02/B28 quarantine on fraud proof), and QuorumKofN verification postures, plus tenant/scope key partitioning against hash-membership existence probes."
area = "authority-and-trust"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/book/research/research-authority.md", "pkgs/id/book/research/lifecycle.md"]
issues = [13583]
depends_on = "IDEA-0006; IDEA-0016; IDEA-TG-04"
unblocks = "Safe federated P2P and multi-tenant hub cache sharing"

[[idea]]
id = "IDEA-TG-06"
title = "Level 5 (FetchImpure) declarative fetch policy and optional fetch-response recording"
statement = "Extend id-caps/src/http_fetch_url.rs and app/world manifests with [[purity.fetch_allow]] rules (exact host[:port], schemes, methods, path prefixes, max bytes, freshness TTL, mandatory credential-header stripping, per-hop redirect and SSRF validation) plus optional content-addressed fetch-response recording for offline audit replay."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-caps/src/http_fetch_url.rs"]
depends_on = "IDEA-0022; IDEA-TG-01; IDEA-0450"
unblocks = "Auditable L5 web/API/Gemini/Gopher apps; L6 gatherer fetch hygiene"

[[idea]]
id = "IDEA-TG-07"
title = "Level 2 (ReproducibleWithDeps) pinned content-addressed dependency closure and dep.read provider"
statement = "Introduce the read-only dep.read capability and manifest [dependencies.pinned] full-digest closure verified via id_core::hash_profile::ProfileDispatch::verify_content before guest entry, enabling L2 certification and Nix-style content-addressed early cutoff without ambient blob or live graph reads."
area = "platform-and-language"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-core/src/hash_profile.rs", "pkgs/id/crates/id-caps/src/library_gate.rs"]
depends_on = "IDEA-0006; IDEA-0080; IDEA-0450; IDEA-TG-01"
unblocks = "IDEA-TG-02; IDEA-TG-04; reproducible Roclet notebooks and static asset transformers"

[[idea]]
id = "IDEA-TG-08"
title = "app.toml and world.toml purity_level schema, used_caps admission gate, and transposition invariance"
statement = "Extend id-cli/src/app_manifest.rs and id-caps/src/world_manifest.rs with backward-compatible purity_level declarations, per-platform effective purity P(A, platform) for declared specializations, static used_caps over-declaration refusal, and Core Purity Invariance verification across platform transpositions."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-cli/src/app_manifest.rs", "pkgs/id/crates/id-caps/src/world_manifest.rs"]
issues = [12921, 14050]
depends_on = "IDEA-0446; IDEA-0447; IDEA-TG-01"
unblocks = "Client pre-flight purity disclosure; honest cross-platform specialization UX"

[[idea]]
id = "IDEA-TG-09"
title = "Static and runtime Embed non-interference and shared-channel breach detector"
statement = "Implement automated detection of Embed Breach Conditions B1-B3 (shared writable journal/KV/clipboard channels, Tier 1-3 layout introspection reading child-influenced state, and cross-slot payload proxying) in id-caps/src/composition_purity.rs and host runtimes, escalating self_purity or refusing admission fail-closed."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-caps/src/composition_purity.rs"]
issues = [10405, 15577]
depends_on = "IDEA-TG-01"
unblocks = "Sound host-isolated workspace embedding for pure meta-apps"

[[idea]]
id = "IDEA-TG-10"
title = "Remix purity-delta re-certification and zero-trust-inheritance gate"
statement = "Bind program_bundle.rs structural lineage and Track B derives-from edges to mandatory whole-closure used_caps re-certification on fork/remix, blocking silent inheritance of upstream publisher signatures or user capability baselines and surfacing purity-level changes in cap_diff pre-flight notices."
area = "discovery"
kind = "proposal"
size = "S"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/crates/id-worlds/src/program_bundle.rs", "pkgs/id/crates/id-caps/src/cap_diff.rs"]
issues = [8546, 12921]
depends_on = "IDEA-0043; IDEA-0060; IDEA-TG-01"
unblocks = "Safe community app remixing and update channels"

[[idea]]
id = "IDEA-TG-11"
title = "Level 3 (JournalPure) nondeterminism capture interceptor and periodic signed checkpoint memoization"
statement = "Formalize the host-mediated L3 contract recording time.now, time.tick, random.u64, players, and host numeric kernels as signed Track B journal entries before guest update, plus replay-mode live-effect blocking with JournalDivergenceError and periodic signed checkpoints bounding cold-join and time-travel replay to O(K)."
area = "worlds-and-runtime"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/book/research/roc.md", "pkgs/id/book/research/scale.md"]
depends_on = "IDEA-0449; IDEA-TG-01; IDEA-TG-03"
unblocks = "IDEA-0310; IDEA-0456; fast O(K) joins on 100k-event worlds"

[[idea]]
id = "IDEA-TG-12"
title = "Purity, Wasmtime NaN-canonicalization, and Content-ID memoization benchmark suite"
statement = "Add reproducible world_bench benchmarks measuring StrictV1 NaN/SIMD/CoW overhead across integer and FP-heavy Roc guests on x86-64 vs ARM64, L1/L2 singleflight memoization speedups at 1,000 concurrent users, L3 checkpoint interval trade-offs on 100k-event journals, and ID-PCAP-v1 capture/replay throughput."
area = "operations"
kind = "proposal"
size = "S"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md", "pkgs/id/book/research/scale.md"]
issues = [5685]
depends_on = "IDEA-TG-02; IDEA-TG-03; IDEA-TG-04; IDEA-TG-11"
unblocks = "Evidence-backed determinism and hub cache tuning policy"
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Verified live as **`OPEN`** in `developing-today/code` on `2026-12-02`:

1. **`#10405`** (_"Design mill supplement: middle-road fleet MCP, ID graph publication, transitive capability purity"_) — Comment linking Track G §4 (`Theorem 1` `Integrate` join + $\top$ escalation for unscoped world/external MCP targets, reconciling `#10405` §10 with `CompositionMode::Embed` Dual-Vector World Purity Contract `IDEA-TG-01` / `IDEA-TG-09`).
2. **`#5955`** (_"id: design program: worlds — advanced Roc libraries, capabilities, permissions, dynamic user functions, licensing"_) — Comment linking Track G §1.1 & §2.3 (`sandbox.rs:153-167` verified Wasmtime `=49.0.7` `StrictV1` determinism gaps `IDEA-TG-03`, `L2` pinned dependency contract `IDEA-TG-07`, and 6-level `library_gate` extension `IDEA-0080`).
3. **`#12921`** & **`#14050`** (_capability-change notices & grant-page rendering / live connect wiring_) — Comment linking Track G §4.3 & §5.2 (Dual-Vector World Purity pre-flight UX displaying both $\Pi_{\text{self}}$ shell isolation and $\Pi_{\text{envelope}}$ workspace risk, per-platform specialization purity deltas `IDEA-TG-08`, and zero-trust-inheritance remix notices `IDEA-TG-10`).
4. **`#14056`** (_"id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer as a feature"_) — Comment linking Track G §2.3 (automatic generation of exact minimal `L1`–`L5` Roc platform profiles including `platform-pure.roc` and `L2` `dep.read` bindings).
5. **`#13583`** (_"id/atlas: define and verify visibility of derived graph and search results per reader profile"_) — Comment linking Track G §3.4 & §5.1 (B18 `scoped_replayable` salted commitments in `ID-PCAP-v1` and `viewer_cap_scope_hash` partitioning of `L4` runtime memoization caches `IDEA-TG-05`).
6. **`#8546`** (_"id: implement program update channels + update flow into worlds"_) — Comment linking Track G §5.2 (`IDEA-TG-10` remix purity-delta re-certification and refusal to inherit trust across author/purity changes).
7. **`#15577`** (_"perf(id): add a hub-level fair guest scheduler"_) — Comment linking Track G §4.3 Part B (`Embed` Breach B4: independent `GuestBurnPermit` per embedded slot + confirmation that non-trapping `UpdateDeadline::Continue(1)` epoch yields preserve `StrictV1` fuel determinism).
8. **`#5685`** (_"design(id): DoS suite & performance benchmark programme"_) — Comment linking Track G §6.2 (`IDEA-TG-12` benchmark suite B-G1..B-G4 for `StrictV1`, singleflight memoization, `L3` checkpoints, and `ID-PCAP-v1`).
9. **`#18437`** (_"ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out"_) — Phase 1 Track G completion comment linking landed dated record (`Refs #18437`, never auto-closing `#18437`).

### New GitHub Issues to File

Each candidate below is distinct from all `109` open `app/id` issues and all `104` open Phase 0 inventory issues verified on `2026-12-02`:

1. **`id-caps: implement 6-level PurityLevel lattice, 58-provider level map, and Dual-Vector World Purity Contract`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Linked Inventory IDs:** `IDEA-0451`, `IDEA-TG-01`, `IDEA-TG-09` (`Refs #18437`, `Refs #10405`)
   - **Dependencies:** Landed `id-caps/src/world_caps/purity.rs`, `composition_purity.rs`, `ceiling_audit.rs`
   - **Acceptance Criteria:**
     - Add `PurityLevel` (`L1Pure`..`L6GathererPipeline` + fail-closed `UnscopedImpure`) with exhaustive 58-of-58 production provider mapping and fail-closed unit/proptest coverage (including `"*"`, `<unknown>`, `RegistryProbe`, unregistered names).
     - Keep `PurityClass` and `CapabilityProfile::is_pure()` 100% backward-compatible.
     - Implement `WorldPurityVector { self_level, envelope_level, ... }` and `Embed` Breach B1–B3 detector (`shared_writable_channel`, `introspection_escalation`, `cross_slot_proxy`) in `composition_purity.rs`, with algebraic property tests proving lattice associativity, commutativity, idempotence, and Theorem 1/Theorem 2 laws.
     - Add `PurityLevelExceedsDeclaration` standing finding to `ceiling_audit.rs` and `derived_level` to `used_caps::PurityPartition`.

2. **`id-worlds: add DeterminismProfile::StrictV1 (NaN canonicalization, deterministic SIMD, CoW off) to sandbox.rs`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`
   - **Linked Inventory IDs:** `IDEA-0298`, `IDEA-0010`, `IDEA-TG-03` (`Refs #18437`, `Refs #5955`)
   - **Dependencies:** `pkgs/id/crates/id-worlds/src/sandbox.rs:153-167` (`wasmtime = "=49.0.7"`)
   - **Acceptance Criteria:**
     - Add `DeterminismProfile::{LegacyV0, StrictV1}` to `sandbox.rs`; `StrictV1` explicitly sets `cranelift_nan_canonicalization(true)`, `wasm_relaxed_simd(false)`, `memory_init_cow(false)`, `wasm_threads(false)`, `wasm_multi_memory(false)`, `wasm_memory64(false)`, `consume_fuel(true)`, non-trapping `epoch_interruption(true)`, and deterministic upfront memory ceiling.
     - Ship benign FP/NaN-bitcast/SIMD/OOM-growth conformance fixtures proving identical `records`, `snapshot`, and `fuel_spent` across x86-64 and ARM64 CI runners.
     - Require `StrictV1` for certified `L1`, `L2`, `L3`, and `L6` compute-phase executions while keeping `LegacyV0` selectable for pre-existing worlds.

3. **`id-worlds: specify and implement ID-PCAP-v1 Phase Capture and Offline Replay Verifier for L6 Gatherer Pipelines`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Linked Inventory IDs:** `IDEA-0451`, `IDEA-0016`, `IDEA-TG-02` (`Refs #18437`)
   - **Dependencies:** `IDEA-TG-01`, `IDEA-TG-03`, `IDEA-0449`, `IDEA-0450`, `b19_signed_receipt.rs`
   - **Acceptance Criteria:**
     - Implement canonical `ID-PCAP-v1` encoder/decoder (graph-native + `*.idpcap` single-file archive) with duplicate-key JSON refusal (`id_core::json_unique`), domain-separated BLAKE3 Merkle input/dep/output commitments, and `prev_phase_receipt_cid` chaining.
     - Implement B19/Ed25519 Gatherer Witness vs. Compute Verifier receipts with sign-time refusal (`IDEA-0016`) and pre-capture credential stripping + `public_replayable` / `scoped_replayable` B18 redaction modes.
     - Ship `id world replay-capture <archive.idpcap>` verifying multi-phase captures offline with zero network and zero live host providers, plus negative fixtures catching tampered inputs, reordered phases, uncertified `L4` phase kernels, missing decryption keys, and divergent outputs (producing fraud evidence).

4. **`id-worlds: implement RuntimeMemoCache (L1-L6 content-ID memoization) with zero-trust verification and singleflight`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Linked Inventory IDs:** `IDEA-0006`, `IDEA-TG-04`, `IDEA-TG-05` (`Refs #18437`, `Refs #13583`)
   - **Dependencies:** `IDEA-TG-01`, `IDEA-TG-03`, `pkgs/id/crates/id-worlds/src/world_cache.rs`
   - **Acceptance Criteria:**
     - Implement domain-separated BLAKE3 runtime memoization keys for `L1`, `L2` (early cutoff), `L3` (checkpoint prefix), `L4` (B18 `viewer_cap_scope_hash` partitioned), `L5` (two-tier fetch + compute), and `L6` (per-phase reuse) with deterministic `fuel_spent <= caller_fuel_limit` sharing and BLAKE3 re-verification on every hit.
     - Add singleflight deduplication for concurrent identical `L1`/`L2`/`L6-phase` hub requests and local-first P2P `iroh-blobs` cache entry exchange with zero central infrastructure.
     - Implement `AlwaysReconstruct`, `TrustedBuilderWithSpotCheck` (with B02/B28 quarantine on fraud proof), and `QuorumKofN` verification postures, plus negative tests proving zero cross-viewer B18 cache-probe leakage.

5. **`id-caps / id-cli: declare L5 fetch_allow policy, L2 pinned dep.read closure, and purity_level manifest gate`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`
   - **Linked Inventory IDs:** `IDEA-TG-06`, `IDEA-TG-07`, `IDEA-TG-08`, `IDEA-TG-10` (`Refs #18437`, `Refs #12921`)
   - **Dependencies:** `IDEA-TG-01`, `IDEA-0446`, `IDEA-0447`
   - **Acceptance Criteria:**
     - Extend `app.toml` (`id-cli/src/app_manifest.rs`) and `world.toml` (`id-caps/src/world_manifest.rs`) with backward-compatible `purity_level`, `[purity.fetch_allow]` (exact host[:port], method, path prefix, TTL, credential strip, `record_fetches`), `[dependencies.pinned]`, and per-platform specialization effective purity $\Pi(A, P)$.
     - Add read-only `dep.read` provider verified via `id_core::hash_profile::ProfileDispatch::verify_content` before guest execution (`L2`).
     - Enforce static `used_caps` admission gate refusing apps whose discovered-used level exceeds declared `purity_level`, plus remix re-certification refusing silent trust/baseline inheritance across `program_bundle.rs` forks.

6. **`id-worlds: implement L3 JournalPure nondeterminism capture interceptor and periodic signed checkpoint memoization`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`
   - **Linked Inventory IDs:** `IDEA-0449`, `IDEA-0456`, `IDEA-TG-11` (`Refs #18437`)
   - **Dependencies:** `IDEA-TG-01`, `IDEA-TG-03`, Track B `IDEA-0449` journal contract
   - **Acceptance Criteria:**
     - Route `time.now`, `time.tick`, `random.u64`, `players`, and `form.result` exclusively through signed Track B journal entries for `L3` worlds, enforcing live-provider disablement and `JournalDivergenceError` during replay.
     - Emit periodic signed checkpoints keyed by `(code_cid, runtime_profile_id, starting_id, latest_id)` so cold joins and time-travel debugging (`IDEA-0456`) bound replay work to $O(K)$ events.

7. **`benches(id): add world_bench benchmarks for StrictV1 NaN determinism, L1-L6 memoization, and ID-PCAP-v1`**
   - **Labels:** `app/id`, `kind/performance`, `effort/s`
   - **Linked Inventory IDs:** `IDEA-TG-12` (`Refs #18437`, `Refs #5685`)
   - **Dependencies:** `IDEA-TG-02`, `IDEA-TG-03`, `IDEA-TG-04`, `IDEA-TG-11`
   - **Acceptance Criteria:**
     - Implement benchmark harnesses B-G1 through B-G4 in `pkgs/id/benches/world_bench.rs` and publish baseline tables (machine spec, sample sizes, medians, exact divergence = 0) into `pkgs/id/book/research/scale.md`.
