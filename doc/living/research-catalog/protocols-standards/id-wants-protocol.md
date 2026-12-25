# ID `wants` Capability Protocol

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27664`, `#28215`, `#28216`
- **Related Entries:** [`roc.md`](../software-tools/roc.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md)
- **Last Updated:** `2026-12-21`

## 1. Overview

The `wants` protocol is the object-capability declaration and enforcement contract between untrusted guest apps (Roc/Rust/Zig Wasm) and ID host runtimes.

## 2. Architecture / Mechanics / Specification

- Closed set of 7 `CapErrorCode` wire values including `cap_denied`.
- Production catalog holds 63 entries (13 platform modules + 50 runtime providers) plus 2 client entries.
- Host routes refuse missing required capabilities with HTTP `403` `"code": "cap_denied"` without spawning guest execution.

## 3. State of the Art & Prior Art

Comparable to WASI capabilities, Deno permissions, Android manifest permissions, and OCAP/CapTP. Strengths: explicit deny-by-default and dynamic contract test enforcement. Limits: `app.toml` adoption of `[capabilities]` and `ABI.md` doc sync remain incomplete.

## 4. Related Entities for Recursive Discovery

- Object-capability (OCAP) model & CapTP/OCapN
- WASI Preview 2 component capability imports

## Supplemental: Relevance to `developing-today/code`

- Spec & contract tests: `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, `wants_protocol_contract.rs`, `pkgs/id/crates/id-web/tests/runs_manifest_caps.rs`.
- Open gaps (`#28216`): `0/338` `pkgs/id/apps/*/app.toml` files declare `[capabilities]`; `pkgs/id/examples/roc-world/ABI.md` matches all 16 `plaza_*` exports in `host/src/host.zig`, while its capability catalog drift (11 vs 50 runtime providers, 6 vs 13 platform modules) is tracked separately.
