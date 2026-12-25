# Google Drive Patch-Series Exchange (`v2.0.0`)

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Lane:** `lane2-decentralization-and-protocols`
- **Tracking Issue(s):** `#20785`, `#27621`
- **Related Entries:** [`testing-doctrine-pbt-mbt.md`](../crosscutting/testing-doctrine-pbt-mbt.md), [`blake3-bao-verified-streaming-content-addressing.md`](blake3-bao-verified-streaming-content-addressing.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-03-21`
- **Related Entries:** [`testing-doctrine-pbt-mbt.md`](../crosscutting/testing-doctrine-pbt-mbt.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

A two-sided immutable patch-transport protocol enabling no-push producer agents to publish linear `git format-patch` stacks to Google Drive for audited, natively tested integration onto `main`.

## 2. Architecture / Mechanics / Specification

- Flat immutable folder layout (`exchange-flat-v1`): `0001-*.patch`, `SHA256SUMS`, `README.md`, `MERGE_GUIDE.md`, and `MANIFEST.json` uploaded strictly last as the atomic publish barrier.
- `MANIFEST.json` records `schema_version: "2.0.0"`, `status` (`ready` | `landed` | `superseded`), `base_sha`, `compiled_by_producer`, `issues`, and per-patch SHA-256 hashes.
- Producers with `compiled_by_producer: false` are treated as statically audited only; integrators must run native builds/tests before merging.
- Drift is absorbed in merge-up commits, never by mutating published `.patch` bytes.

## 3. State of the Art & Prior Art

Comparable to git email patch workflows (`git send-email` / `b4` / Lore), Gerrit patchsets, and stacked PR tools. Strengths: works without push credentials, strong SHA-256 auditability, zero history rewriting. Limits: lags under fast-moving `main` branches and requires strict stop-beacon discipline (e.g., `#21513` post-`b397`).

## 4. Related Entities for Recursive Discovery

- `b4` / Lore mbox patch tooling
- Git patch-id deduplication

## Supplemental: Relevance to `developing-today/code`

- `b4` / Lore mbox patch tooling & `patatt` cryptographic patch attestation
- `git patch-id` content-based deduplication across rebases
- BLAKE3/Bao verified streaming for large binary/asset patch bundles ([`blake3-bao-verified-streaming-content-addressing.md`](blake3-bao-verified-streaming-content-addressing.md))

## 6. Concrete Relevance to `developing-today/code`

- **Normative Contract & Tooling:** [`doc/living/patch-series-exchange.md`](../../patch-series-exchange.md) (r5), `scripts/drive_patch_tools.py`, and `.agents/skills/drive-patch-integrator/SKILL.md`.
- **Scale Snapshot (2026-12-20 baseline):** `published/` held 5,676 folders (596 post-Wave-20: 264 post-STOP-CLOSED `#21513` `b398–b463` + 332 Lane A/B/C/other series), plus the active 4-lane Research Library batches.
- **Actionable Evolution:** Standardize `git patch-id` recording in `MANIFEST.json` (optional field) so integrators can automatically detect already-landed or cherry-picked patches during high-volume wave replays.

## 5. Related Entities for Recursive Discovery

1. **Non-Atomic Multi-File Upload Races:** If an integrator scans a folder before `MANIFEST.json` lands, it sees partial `.patch` files; the strict **manifest-last** rule converts Drive's non-transactional file API into a safe single-object commit point.
2. **File-Overlap Merge Conflicts Across Concurrent Lanes:** Multiple scheduled lanes editing a shared monolithic tracker (e.g., a single `STATUS.md`) cause constant 3-way merge conflicts during batch integration. **Mitigation (Active in Research Library):** Emit 100% file-disjoint per-batch trackers (`STATUS-lane<N>-b<MMM>.md`) and defer rollup indexing to CI.
3. **Cross-Batch Relative Link Drift:** Linking from a newly published batch to an unmerged file sitting in another Drive bundle breaks link-integrity checks on `origin/main`; producers must restrict relative links strictly to `origin/main` + the current batch.
4. **Stop-Beacon & High-Velocity `main` Lag:** Under fast-moving `main`, stale `base_sha` values increase `git am --3way` rebase work and require explicit stop-beacon discipline (e.g., `#21513` post-`b397`).

## 4. Failure Modes & Distributed-Systems Hazards

| Protocol / Tool                                   | Transport                         | Atomicity & Integrity                               | Disconnected / No-Push Fit                                     |
| ------------------------------------------------- | --------------------------------- | --------------------------------------------------- | -------------------------------------------------------------- |
| **Drive Patch Exchange (`v2.0.0` / `r3`–`r5`)**   | Google Drive flat folders         | `MANIFEST.json`-last publish barrier + `SHA256SUMS` | First-class; requires zero GitHub push tokens                  |
| **`git send-email` / `b4` / Lore (Linux Kernel)** | SMTP / public-inbox mbox archives | DKIM/patatt attestation + `git patch-id` tracking   | First-class; text-only, high maintainer ergonomics             |
| **`git bundle` (Binary Packfile)**                | Object store / sneakernet / Drive | Git packfile SHA-1/SHA-256 object graph             | Compact for binary diffs, less human-inspectable than `.patch` |
| **Stacked PRs (Graphite / Gerrit)**               | Forge API / Git push              | Server-side ref updates                             | Requires live push credentials                                 |

## 3. State of the Art & Prior Art Comparison

- **Flat Immutable Folder Layout (`exchange-flat-v1`, Repo Normative):** Each series lives in `published/<slug>-v<N>/` containing `0001-*.patch` ... `NNNN-*.patch`, `SHA256SUMS`, `README.md`, `MERGE_GUIDE.md`, optional `PROPOSED_ISSUES.md`, and `MANIFEST.json` uploaded **strictly last** as the atomic publish barrier.
- **Manifest Contract (Repo Normative):** `MANIFEST.json` records `schema_version: "2.0.0"`, `layout: "exchange-flat-v1"`, `exchange_contract`, `status` (`ready` | `landed` | `superseded`), `immutable: true`, `base_sha`, `compiled_by_producer`, `issues` (`Refs #N` only), and per-patch SHA-256 digests.
- **Claim Coordination (`claims/`, Repo Normative):** Producers publish a claim note under `claims/` before or as authoring starts, keeping `published/<slug>-v<N>/` free of mutable WIP or trashed files while allowing concurrent lanes to verify non-overlapping slices.
- **Two-Sided Trust Boundary (Repo Normative):** Bundles with `compiled_by_producer: false` are explicitly treated as statically audited only; the integrator replays via `sha256sum -c` + `git am --3way` and runs native builds/tests before landing. Drift is absorbed in merge-up commits, never by mutating published `.patch` bytes (fixes ship as `-v<N+1>` with the prior manifest marked `superseded`).

## 2. Architecture, Mechanics & Specification

A two-sided immutable patch-transport protocol enabling no-push producer agents to publish linear `git format-patch` stacks to Google Drive for audited, natively tested integration onto `main`. This refresh formalizes the protocol's distributed-systems properties—specifically its **atomic publish barrier**, **file-disjoint concurrency control**, content-addressing trade-offs (`SHA-256` vs. `BLAKE3`), and failure modes under high-velocity multi-lane operation.

- **Status:** `Researched (Deep — Refreshed)`
- Normative contract: [`doc/living/patch-series-exchange.md`](../../patch-series-exchange.md) (r5).
- Tooling: `scripts/drive_patch_tools.py` + `.agents/skills/drive-patch-integrator/SKILL.md`.
- As of 2026-12-20: `published/` holds 5,676 folders (596 post-Wave-20: 264 post-STOP-CLOSED `#21513` `b398–b463` + 332 Lane A/B/C/other series).
