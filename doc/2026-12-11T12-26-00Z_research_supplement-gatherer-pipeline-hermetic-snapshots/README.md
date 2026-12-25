# Supplement — Gatherer Pipelines (Levels 5 & 6): Hermetic Fetch Separation & Verifiable Snapshots

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track G record, §2.3 (Levels 5 & 6 — `FetchImpure` & `GathererPipeline`) — [`doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md`](../2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md)
- **Cells covered:** `G19`–`G21` (batch `21513-b16`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track G §2.3 defines **Level 5 (`FetchImpure`)** and **Level 6 (`GathererPipeline`)** to solve a practical tension: real-world apps frequently need live external data (RSS feeds, weather APIs, sports brackets, package indexes), yet mixing live network I/O directly with business logic destroys deterministic replay, offline execution, and cacheability. A Level 6 Gatherer Pipeline splits execution into an **impure, network-facing gather phase** that seals its outputs into content-addressed snapshots, followed by a **pure, offline transform/render phase** (`Level 1`/`Level 2`) that consumes only those immutable snapshots. This supplement anchors that two-phase pattern in five production hermetic-build and provenance standards.

## 2. Two-phase fetch-vs-build isolation — Nix FODs & Bazel Hermeticity (`G19`)

- **Nix Fixed-Output Derivations / FODs (source S1):** Nix normally blocks all network access inside build sandboxes. The sole exception is a **Fixed-Output Derivation** declaring `outputHash`, `outputHashAlgo`, and `outputHashMode`: the builder is allowed network access to fetch external bytes, and the store **rejects the output unless its cryptographic digest matches the declared `outputHash`**. Downstream derivations consume only that hash-verified store path in a completely network-free sandbox.
- **Bazel Hermeticity (source S4):** Separates the **loading/fetch phase** (repository rules pulling external dependencies pinned by SHA-256 digests and lockfiles) from the **execution phase** (hermetic build actions that see only explicitly declared input files, never ambient network or host environment variables).
- **Inference for ID:** ID's Level 6 Gatherer Pipeline mirrors Nix FODs and Bazel repository rules: the gatherer shell holds narrow scoped network capabilities and writes a sealed, content-addressed `GatherSnapshot` node into the graph; the downstream Roc app runs at Level 1/2 (`Pure` / `ReproducibleWithDeps`) with **zero network capabilities**, reading only the sealed snapshot digest.

## 3. Verifiable provenance envelopes — in-toto & SLSA Provenance v1.0 (`G20`)

Recording _what_ bytes were gathered is only half the contract; consumers also need to audit _which_ gatherer fetched them, _from where_, and _when_:

- **in-toto Attestation Framework (source S3):** Defines a layered JSON attestation model: an **Envelope** (DSSE signature wrapper) enclosing a **Statement** (`subject` list of `{name, digest}` pairs + `predicateType` + `predicate`).
- **SLSA Provenance v1.0 (source S2):** Standardizes the `predicate` schema into `buildDefinition` (`buildType`, `externalParameters`, `internalParameters`, `resolvedDependencies`) and `runDetails` (`builder.id`, `metadata.invocationId`, `startedOn`, `finishedOn`).
- **Inference for ID:** Attaching an in-toto/SLSA-shaped provenance record to every `GatherSnapshot` lets users inspect exactly which external endpoint and timestamp produced a graph snapshot — and lets downstream pure apps replay against historical snapshots deterministically without re-contacting the external API.

## 4. Content-addressed multi-asset snapshot bundles — OCI Image Manifests (`G21`)

- **OCI Image Manifest Specification (source S5):** Bundles a configuration object plus an ordered list of immutable content-addressed layers (`mediaType`, `digest`, `size`, optional `annotations`) into a single JSON manifest whose own SHA-256 digest uniquely identifies the entire snapshot.
- **Lesson for ID Level 6 snapshots (inference for ID):** When a gatherer fetches multiple related resources (e.g., an API response JSON plus referenced thumbnails or feeds), sealing them into an OCI-style content-addressed manifest node guarantees atomic cutover: downstream readers see either the complete consistent snapshot `M_t` or the previous snapshot `M_{t-1}`, never a half-updated mix.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** Nix Reference Manual — _Advanced Attributes (Fixed-Output Derivations)_: <https://nixos.org/manual/nix/stable/language/advanced-attributes.html>
- **S2:** SLSA Specification — _Provenance v1.0_: <https://slsa.dev/spec/v1.0/provenance>
- **S3:** in-toto — _Attestation Framework_: <https://github.com/in-toto/attestation>
- **S4:** Bazel Documentation — _Hermeticity_: <https://bazel.build/basics/hermeticity>
- **S5:** Open Container Initiative — _OCI Image Manifest Specification_: <https://github.com/opencontainers/image-spec/blob/main/manifest.md>
  Recording _what_ bytes were gathered is only half the contract; consumers also need to audit _which_ gatherer fetched them, _from where_, and _when_:
- **S1:** Nix Reference Manual — _Advanced Attributes (Fixed-Output Derivations)_: <https://nixos.org/manual/nix/stable/language/advanced-attributes.html>
- **S2:** SLSA Specification — _Provenance v1.0_: <https://slsa.dev/spec/v1.0/provenance>
- **S3:** in-toto — _Attestation Framework_: <https://github.com/in-toto/attestation>
- **S4:** Bazel Documentation — _Hermeticity_: <https://bazel.build/basics/hermeticity>
- **S5:** Open Container Initiative — _OCI Image Manifest Specification_: <https://github.com/opencontainers/image-spec/blob/main/manifest.md>
