# Supplement — The Six-Level Purity Taxonomy and Embed / Reuse / Remix / Transpose Contracts

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track G record, §2, §4, §5 (`IDEA-0451`) — [`doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md`](../2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md)
- **Cells covered:** `G10`–`G12` (batch `21513-b9`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or project documentation URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track G establishes ID's **6-level purity and reproducibility taxonomy (`IDEA-0451`)** (L1 Pure, L2 Reproducible-with-Dependencies, L3 Journal-Pure, L4 Graph-Contained, L5 Fetch-Impure, L6 Gatherer/Phase Pipelines, plus fail-closed top $\top$), formalizes `Embed` vs. `Integrate` composition (§4), and defines operational semantics for **Embed, Reuse, Remix, and Transpose** (§5.2).

A term census of the frozen Track G record (`2026-12-11`) reveals three unexamined deployed precedents: `Dhall` appears **0** times, `Starlark` appears **0** times, and `SPDX` / `SBOM` each appear **0** times. Examining how deployed hermetic ecosystems enforce totality, deterministic evaluation, and license/provenance propagation under remixing closes major operational gaps before `IDEA-0451` freezes.

## 2. Dhall, Starlark, Nix, and Reproducible Builds — deployed purity boundaries

### History and purpose

- **Dhall (source S1)** is a programmable, **total** (guaranteed terminating, non-Turing-complete) configuration language with built-in **semantic integrity hashes** (`sha256:...`) over alpha-beta-normalized ASTs so cosmetic refactors do not invalidate content hashes while any semantic change is caught immediately.
- **Starlark (Bazel, source S2)** is a deterministic, hermetic Python dialect with frozen globals, deterministic iteration order, and zero ambient I/O — proving that practical build/app logic can stay strictly L1/L2 pure without sacrificing readability.
- **Nix (source S3)** separates pure derivations from **fixed-output derivations (FODs)** — the exact deployed counterpart of Track G's **L5 Fetch-Impure -> L2 Reproducible-with-Dependencies** boundary (network fetch is permitted ONLY if the output matches a pinned cryptographic hash).
- **Reproducible Builds (source S4)** documents the real-world sources of hidden impurity that defeat naive purity claims: timestamps (`SOURCE_DATE_EPOCH`), locale/collation order, filesystem `readdir` order, and parallel race schedules.

### Extracted useful ideas and learnings

- **Fixed-output boundary for L5 -> L2 promotion.** Nix's FOD pattern validates Track G's Gatherer/Phase Pipeline (L6): an impure gatherer phase fetches external data and emits a content-addressed blob; downstream phases consume only that pinned hash and run as strictly pure L1/L2 computations.
- **Semantic hashing vs. raw byte hashing for `Reuse` and `Transpose`.** Dhall's normalized-AST hashing shows why ID's `Reuse` and `Transpose` operations (§5.2) should distinguish **content-byte identity** (exact blob hash) from **interface/schema compatibility** (typed contract hash), so transposing an app onto a new skin or tileset preserves verifiable behavioral equivalence.
- **Ambient nondeterminism checklist.** Starlark and Reproducible Builds prove that banning network/filesystem I/O is necessary but insufficient for L1/L2 purity: ID's runtime must also freeze map iteration order, clock/timezone inputs, and PRNG seeds.

## 3. Embed, Reuse, Remix, and Transpose — SPDX license & provenance propagation

### Failure mode in creative remix ecosystems

Track G §5.2 defines `Remix` (forking a world/app with modifications) and `Transpose` (rebinding an app's assets or platform projection while keeping core logic). In open-source and creative ecosystems (Scratch, npm, Hugging Face), frictionless remixing without **automated provenance and license-compatibility tracking** creates two recurring failures:

- **License laundering / incompatibility.** Remixing an AGPL or CC-BY-SA world component into a proprietary or incompatible host silently violates upstream terms (connecting directly to `#5979` SPDX license tooling).
- **Broken attribution chains.** Multi-hop remixes lose the upstream author/commit lineage needed for security advisories and vulnerability recalls.

### Concrete contract for Track G §5.2

Every `Embed`, `Reuse`, `Remix`, or `Transpose` operation in ID should emit a lightweight **SPDX 3.0 / expression-compatible provenance edge** (source S5) on the resulting graph node recording `(parent_content_id, operation_kind, declared_spdx_expression, purity_level)`. Admission can then mechanically verify both **purity-lattice soundness** (§4) and **license-expression presence** before publishing a remix.

## 4. Extracted ideas — mapping to ID

| Precedent mechanism                               | Track G counterpart                      | Verdict for ID                                                            |
| ------------------------------------------------- | ---------------------------------------- | ------------------------------------------------------------------------- |
| Nix Fixed-Output Derivations (FODs)               | §2 L5/L6 Gatherer -> L2 boundary         | **Steal** hash-pinned fetch boundary separating gather from pure compute  |
| Starlark deterministic iteration & frozen globals | §2 L1/L2 pure execution                  | **Steal** explicit ban on nondeterministic map iteration & ambient clocks |
| Dhall semantic integrity hashes                   | §5.1–5.2 memoization & `Transpose`       | **Adapt** separate behavioral-contract hash from asset-skin hash          |
| Reproducible Builds `SOURCE_DATE_EPOCH`           | §2 L2 reproducibility receipts           | **Steal** canonicalized build/eval environment inputs                     |
| SPDX expression & provenance graph edges          | §5.2 `Embed`/`Reuse`/`Remix`/`Transpose` | **Steal** automated license + parent-CID provenance edge on every remix   |

## 5. Annotations on the frozen Track G record

- **Annotation G10 (Track G §2 — Missing Dhall/Starlark determinism lessons):** `Dhall` and `Starlark` each appear **0** times in Track G. Starlark's deterministic iteration and Reproducible Builds' ambient-input checklist (timestamps, locale, map order) should be explicit admission requirements for L1/L2 apps.
- **Annotation G11 (Track G §2.3 — Nix FODs as the operational proof for L5/L6):** Track G cites Nix 13 times, but should explicitly name **fixed-output derivations** as the proven pattern for turning an impure L5 fetch into a memoizable, offline-replayable L2 dependency.
- **Annotation G12 (Track G §5.2 — Missing SPDX provenance propagation on `Remix`/`Transpose`):** `SPDX` and `SBOM` each appear **0** times in Track G. Adding an automated SPDX expression + parent-CID provenance edge on every `Embed`/`Reuse`/`Remix`/`Transpose` graph node prevents silent license laundering and enables downstream security recall (linking `#5979`).

## 6. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** Dhall configuration language (totality and semantic integrity checks): <https://dhall-lang.org/>
- **S2.** Starlark specification (deterministic hermetic evaluation): <https://github.com/bazelbuild/starlark>
- **S3.** Nix Reference Manual (pure vs. fixed-output derivations): <https://nix.dev/manual/nix/2.34/>
- **S4.** Reproducible Builds documentation (timestamps, locale, environment determinism): <https://reproducible-builds.org/docs/>
- **S5.** SPDX Specifications (license expressions and SBOM provenance): <https://spdx.dev/use/specifications/>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md` (§2, §4, §5).
  | Precedent mechanism | Track G counterpart | Verdict for ID |
  | --- | --- | --- |
  | Nix Fixed-Output Derivations (FODs) | §2 L5/L6 Gatherer -> L2 boundary | **Steal** hash-pinned fetch boundary separating gather from pure compute |
  | Starlark deterministic iteration & frozen globals | §2 L1/L2 pure execution | **Steal** explicit ban on nondeterministic map iteration & ambient clocks |
  | Dhall semantic integrity hashes | §5.1–5.2 memoization & `Transpose` | **Adapt** separate behavioral-contract hash from asset-skin hash |
  | Reproducible Builds `SOURCE_DATE_EPOCH` | §2 L2 reproducibility receipts | **Steal** canonicalized build/eval environment inputs |
  | SPDX expression & provenance graph edges | §5.2 `Embed`/`Reuse`/`Remix`/`Transpose` | **Steal** automated license + parent-CID provenance edge on every remix |
