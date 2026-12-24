# Roc Programming Language & Platform Architecture

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#18437`, `#28315`, `#28318`, `#28322`
- **Related Entries:** [`id-wants-protocol.md`](../protocols-standards/id-wants-protocol.md), [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`deterministic-replay-overlays.md`](../topics-concepts/deterministic-replay-overlays.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Roc is a purely functional programming language designed around a strict separation between **applications** (pure logic expressing state transitions and effects as typed tasks) and **platforms** (host runtimes implementing I/O, rendering, storage, and networking). Roc 0.1.0 was officially released in late 2026 with `roc-ray` and package-manager tooling maturing alongside it.

## 2. Architecture / Mechanics / Specification

- Single pure application core compiles across multiple target hosts (`stdio`, `web-wasm`, `world`, `html`, `gopher`, `gemini`, `telnet`, `ssh`).
- Built-in `expect` assertions enable fast inline property and unit tests.
- Host-provided capability gates limit side effects to declared interfaces.

## 3. State of the Art & Prior Art

Comparable to Elm (pure TEA model extended beyond browsers), Unison (content-addressed functional systems), and Wasm component guests. Strengths: strict purity guarantees deterministic replay and easy cross-host portability. Current limits: compiler API churn across nightlies and missing prebuilt binaries in minimal Linux containers.

## 4. Related Entities for Recursive Discovery

- Wasmtime Component Model / WASI Preview 2
- Elm Architecture (TEA)
- Unison Namespace & Content-Addressed Codebase
- Fantasy consoles (PICO-8, TIC-80, WASM-4)

## Supplemental: Relevance to `developing-today/code`

- `pkgs/id/apps/` holds 370 apps with `app.toml` manifests on `main`, built against the pinned Roc nightly in `pkgs/id/nix/roc-version` (`nightly-2026-10-04-130536d`).
- 77 shared Roc packages (`package.roc`) live in `pkgs/id/packages/*` (`id-sim-sdk`, `id-live`, `id-scene`, `id-app-kit`, `id-graph`, `id-sprites`, etc.).
- Constraint on this VM: `roc` binary is absent locally, so `.roc` changes (including PR `#28159` and Wave 4 Lane A/B Roc series) must stay CI-gated until executed on a runner with pinned Roc.
