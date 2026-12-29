---
created: 2026-12-20
last-modified: 2026-12-26
revision: 3
---

# Fail-Closed Security, Formal Policy Verification & Jurisdiction Isolation

- **Status:** `Deep Research Complete`
- **Category:** `crosscutting`
- **Lane:** `lane-4-databases-authz-infra`
- **Slug:** `security-fail-closed-jurisdictions`
- **Tracking Issue(s):** `#3401`, `#9935`, `#15479`, `#15481`, `#15538`, `#20785`, `#27686`
- **Related Entries:** [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`id-wants-protocol.md`](../protocols-standards/id-wants-protocol.md)
- **Last Researched At:** `2026-12-20`
- **Last Updated:** `2026-12-26`
- **Next Refresh At:** `2027-03-20`

## 1. Overview

**Fail-closed security** guarantees that any missing runtime binding, unsupported data-residency jurisdiction, unverified capability, absent caller credential, or mismatched tenant ID terminates in an explicit refusal (`401`/`403`/`503`) — with **zero silent fallback** to default, unrestricted, or cross-tenant namespaces. In distributed edge + local-first platforms, upholding fail-closed invariants requires defense in depth across three layers: (1) **front-door header sanitization**, (2) **sole-owner jurisdiction routing** over raw storage bindings, and (3) **formally verifiable deny-by-default authorization policies** (such as CNCF Sandbox **Cedar** + **Cedar Analysis**).

## 2. Architecture & Defense-in-Depth Mechanics

### Layer 1: Front-Door Sanitization & Authenticated Context

- **Unconditional Header Stripping:** The central front door strips all client-supplied internal routing/identity headers (`x-binding-id`, `x-jurisdiction`, `authorization`, `x-actor-*`) before invoking internal handlers, preventing header-smuggling privilege escalation.
- **Short-Lived Caller Proofs:** Service-to-service hops carry short-lived HMAC or Cloudflare Access JWT proofs bound to explicit audience and tenant scopes rather than static shared secrets.

### Layer 2: Sole-Owner Jurisdiction Routing

- **Single Binding Authority:** Jurisdiction routing (`routing.ts`) owns per-user R2 bucket bindings (`BLOBS_*` via `blobsBindingFor()`) and Durable Object stubs (`tenantWorkerStub`, `userStub`, `publicPlaneStub`, `tenantOpsStub`), while `world-blob-plane.ts` and `capabilities.ts` govern world-owned (`WORLD_BLOBS_*`) bucket bindings; business logic never holds raw storage handles directly.
- **Physical Bucket Segregation:** Per-user (`BLOBS_*`) and world-owned (`WORLD_BLOBS_*`) R2 buckets are physically separated per jurisdiction (`US`, `EU`, and `fedramp` where entitled) across `wrangler.toml`, `wrangler.deploy.toml`, and `wrangler.test.toml`. If an entitlement is absent from the deployment config, `blobsBindingFor()` refuses the request rather than falling back to a default US bucket.

### Layer 3: Formally Verifiable Policy Guardrails (Cedar + OpenFGA)

- **Deny-by-Default Policy-as-Code:** Embedding **Cedar** (Rust/Wasm, CNCF Sandbox Oct 2025) at the front door enforces explicit `permit`/`forbid` rules against a typed schema in microseconds alongside OpenFGA ReBAC checks.
- **CI Regression Proofs (`Cedar Analysis`):** Running `Cedar Analysis` (open-sourced June 2025) in CI mathematically proves whether a policy change makes access broader, narrower, or equivalent across _every possible request_ — catching accidental cross-jurisdiction leaks before deploy rather than relying solely on hand-written unit tests.
- **Agentic Sub-Agent Attenuation:** When AI agents or automated runners invoke tools, Cedar policies enforce strictly attenuated sub-agent scopes per tool call.

## 3. Common Failure Modes

- **Silent Default Fallback:** Accepting `jurisdiction ?? "us"` when a tenant record is missing or malformed silently violates EU/GDPR or FedRAMP residency commitments.
- **Unclean Cache Keys:** Sharing CDN/KV cache keys across jurisdictions without prefixing `(jurisdiction, tenant_id)` leaks cross-region data even when origin storage is segregated.
- **Stale ReBAC Tuples:** Caching OpenFGA/SpiceDB group memberships without snapshot tokens allows recently revoked users to pass stale checks during the cache window.

## 4. Concrete Relevance to `developing-today/code`

- **Implemented Baseline:** Enforced in `pkgs/id/hosted-worker/src/{worker.ts,routing.ts,front-door-auth.ts,world-blob-plane.ts,capabilities.ts}` (covered by 92 `.test.ts` suites in `pkgs/id/hosted-worker/`).
- **Wave 3 Entitlement Discipline:** When `fedramp` entitlement is rejected by the Cloudflare API on account `234b866b99ce2b142d7963d8d139cbfa`, the binding remains intentionally omitted so `blobsBindingFor()` fails closed cleanly (`#27686`).
- **Next Hardening Step:** Add a Cedar schema + `Cedar Analysis` CI gate covering jurisdiction routing, tenant isolation, and agent tool-call boundaries.

## 5. Primary Sources

- Gluu, _Cedar vs OpenFGA vs Rego: Policy Languages Compared_ (2026-12-06 — Cedar Analysis formal verification in CI/CD & AI agent authorization): https://gluu.org/topics/cedar-policy-languages
- Related catalog entries: [Cloudflare `workerd`](../software-tools/cloudflare-workerd.md), [id-wants-protocol](../protocols-standards/id-wants-protocol.md)

## Change log

- r1 (2026-12-20): Active baseline entry covering `pkgs/id/hosted-worker/` front-door sanitization, `routing.ts`, and Wave 3 `fedramp` fail-closed handling.
- r2 (2026-12-20): Upgraded to `Deep Research Complete` in Lane 4 Batch 004 with 3-layer defense-in-depth framing, Cedar + `Cedar Analysis` formal CI verification, cache-key/ReBAC failure modes, and agentic scope attenuation.
- r3 (2026-12-26): Moved misplaced bottom YAML frontmatter to top, consolidated reversed Layer 3->1 sections and duplicate H1/status headers, and removed three broken links to nonexistent `openfga-cedar-rebac-abac-hybrid.md`.
