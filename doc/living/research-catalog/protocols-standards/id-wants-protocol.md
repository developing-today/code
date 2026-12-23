# ID `wants` Capability Protocol

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27664`, `#28215`, `#28216`
- **Related Entries:** [`roc.md`](../software-tools/roc.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

The `wants` protocol is the object-capability declaration and enforcement contract between untrusted guest apps (Roc/Rust/Zig Wasm) and ID host runtimes.

## 2. Architecture / Mechanics / Specification

- Closed set of 7 `CapErrorCode` wire values (`cap_denied`, `unknown_cap`, `bad_args`, `failed`, `actor_denied`, `outside_ceiling`, `result_too_large`).
- Production catalog (`PRODUCTION_CATALOG_ENTRIES`) holds 63 entries (13 `PlatformModule` + 50 runtime providers: 44 `Request`, 5 `Subscription`, 1 `Event`) plus 2 `CLIENT_CATALOG_ENTRIES`.
- Host routes refuse missing required capabilities with HTTP `403` `"code": "cap_denied"` without spawning guest execution.

## 3. State of the Art & Prior Art

Comparable to WASI capabilities, Deno permissions, Android manifest permissions, and OCAP/CapTP. Strengths: explicit deny-by-default and dynamic contract test enforcement. Limits: `app.toml` adoption of `[capabilities]` remains incomplete.

## 4. Related Entities for Recursive Discovery

- Object-capability (OCAP) model & CapTP/OCapN
- WASI Preview 2 component capability imports

## Supplemental: Relevance to `developing-today/code`

- Spec & contract tests: `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, `pkgs/id/crates/id-caps/tests/wants_protocol_contract.rs`, `pkgs/id/crates/id-web/tests/runs_manifest_caps.rs`.
- Open gaps (`#28216`): `0/370` `pkgs/id/apps/*/app.toml` files declare `[capabilities]` (`108/370` declare non-empty `[platforms].permissions`). Previously noted `pkgs/id/examples/roc-world/ABI.md` drift is resolved (all 16 `plaza_*` exports match `host/src/host.zig` and `platform*.roc`).
