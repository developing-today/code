# Testing Doctrine (PBT, MBT & Named Oracles)

- **Status:** `Active Baseline`
- **Category:** `crosscutting`
- **Tracking Issue(s):** `AGENTS.md`, `#27622`, `#27678`
- **Related Entries:** [`version-algebra-git-tags.md`](../topics-concepts/version-algebra-git-tags.md), [`drive-patch-exchange-v2.md`](../protocols-standards/drive-patch-exchange-v2.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Repository-wide verification standard: use **property-based testing (PBT)** where code has invariants, **model-based testing (MBT)** where a spec or reference model exists, and require **every automated test to name its oracle**. Example-based tests remain appropriate for smoke and acceptance checks.

## 2. Architecture / Mechanics / Specification

- Rust crates use `proptest` (`pkgs/id`, `pkgs/fleet`).
- Node/JS test suites include deterministic seeded state-machine drivers (e.g., `test/store-discovery.test.mjs` 1,000-step MBT driver and 1,000-trial PBT).
- Never merge unverified code when a required compiler/library is absent (keep PRs CI-gated).

## 3. State of the Art & Prior Art

Inspired by QuickCheck, Hypothesis, Antithesis/FoundationDB deterministic simulation testing (DST), and TLA+ model checking.

## 4. Related Entities for Recursive Discovery

- Deterministic Simulation Testing (DST / FoundationDB / TigerBeetle)
- Mutation testing (`cargo-mutants`)

## Supplemental: Relevance to `developing-today/code`

- Codified in `AGENTS.md` (`doc/agents/testing-doctrine.md`) and `memory/topics/testing-doctrine-2026-11-04.md`.
- Enforce zero-test guards (`running N > 0`, `0 failed`) when verifying Drive patch series.
