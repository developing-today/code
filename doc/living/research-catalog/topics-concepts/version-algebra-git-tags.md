# Version Algebra & Git-Tag Release Authority

- **Status:** `Active Baseline`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#25896`, `#25899`, `#25900`
- **Related Entries:** [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`testing-doctrine-pbt-mbt.md`](../crosscutting/testing-doctrine-pbt-mbt.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Formalizes version derivation using Git tags as the sole system of record across three domains: **repo**, **unit** (`<unit>/vX.Y.Z`), and **build-feature** prerelease/metadata strings.

## 2. Architecture / Mechanics / Specification

- Full deploy → repo minor bump; standard deploy → repo patch bump.
- Per-unit bumps derived from changes since the unit's last attested tag; refuses non-exact-next versions.
- Deterministic prerelease/build metadata field order (branch, `g<sha>`, actor, datetime, Actions run/attempt, dirty).
- Tag push acts as the concurrency commit point (no mutable local counters).

## 3. State of the Art & Prior Art

Comparable to Changesets, Release Please, SemVer 2.0, and Nix flake locks. Strengths: auditable, reproducible, race-free via atomic Git ref creation. Limits: requires consistent tag attestation across CI and local deploys.

## 4. Related Entities for Recursive Discovery

- SLSA provenance & in-toto attestations
- Sigstore / cosign signed Git tags

## Supplemental: Relevance to `developing-today/code`

- Normative spec: `doc/2026-12-15T12-07-22Z_design_version-algebra/` (PR `#25950`).
- Implementation `#25900` (`archer/25900-version-core` @ `125e7d9a`) is queued to merge in Wave 2.
