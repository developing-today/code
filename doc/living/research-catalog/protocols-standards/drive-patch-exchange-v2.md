# Google Drive Patch-Series Exchange (`v2.0.0`)

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#20785`, `#27621`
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

- Normative contract: [`doc/living/patch-series-exchange.md`](../../patch-series-exchange.md) (r5).
- Tooling: `scripts/drive_patch_tools.py` + `.agents/skills/drive-patch-integrator/SKILL.md`.
- As of 2026-12-20: `published/` holds 5,676 folders (596 post-Wave-20: 264 post-STOP-CLOSED `#21513` `b398–b463` + 332 Lane A/B/C/other series).
