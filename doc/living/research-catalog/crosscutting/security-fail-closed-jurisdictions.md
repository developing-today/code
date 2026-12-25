# Fail-Closed Security & Jurisdiction Isolation

- **Status:** `Active Baseline`
- **Category:** `crosscutting`
- **Lane:** `lane-4-databases-authz-infra`
- **Status:** `Deep Research Complete`
- **Last Researched At:** `2026-12-20`
- **Next Refresh At:** `2027-03-20`
- **Tracking Issue(s):** `#20785`, `#27686`, `#3401`, `#9935`, `#15479`, `#15481`, `#15538`
- **Related Entries:** [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`id-wants-protocol.md`](../protocols-standards/id-wants-protocol.md), [`openfga-cedar-rebac-abac-hybrid.md`](../software-tools/openfga-cedar-rebac-abac-hybrid.md)
- **Tracking Issue(s):** `#27686`, `#3401`, `#9935`, `#15479`, `#15481`, `#15538`
- **Related Entries:** [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`id-wants-protocol.md`](../protocols-standards/id-wants-protocol.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Security posture where every missing binding, unsupported jurisdiction, invalid capability, absent caller credential, or mismatched tenant ID results in an explicit error refusal (`401`/`403`/`503`) with zero silent fallback to unrestricted or shared namespaces.

## 2. Architecture / Mechanics / Specification

- Central front door strips client-supplied internal headers (`x-binding-id`, `x-jurisdiction`, `authorization`, `x-actor-*`) before forwarding.
- Jurisdiction routing (`routing.ts`) owns per-user R2 bucket bindings (`BLOBS_*` via `blobsBindingFor()`) and DO stubs (`tenantWorkerStub`, `userStub`, `publicPlaneStub`, `tenantOpsStub`), while `world-blob-plane.ts` and `capabilities.ts` govern world-owned (`WORLD_BLOBS_*`) bucket bindings.
- Separate R2 buckets per jurisdiction for per-user (`BLOBS_*`) and world-owned (`WORLD_BLOBS_*`) objects declared in `wrangler.toml` / `wrangler.deploy.toml` / `wrangler.test.toml`.

## 3. State of the Art & Prior Art

Aligned with Zero Trust architecture, capability-based security, and GDPR/FedRAMP regional residency isolation.

## 4. Related Entities for Recursive Discovery

- Cloudflare Access JWT verification
- HMAC short-lived service caller contexts

## Supplemental: Relevance to `developing-today/code`

- **Deny-by-Default Policy-as-Code:** Embedding **Cedar** (Rust/Wasm, CNCF Sandbox Oct 2025) at the front door enforces explicit `permit`/`forbid` rules against a typed schema in microseconds (see [OpenFGA & Cedar Hybrid AuthZ](../software-tools/openfga-cedar-rebac-abac-hybrid.md)).
- **CI Regression Proofs (`Cedar Analysis`):** Running `Cedar Analysis` (open-sourced June 2025) in CI mathematically proves whether a policy change makes access broader, narrower, or equivalent across _every possible request_—catching accidental cross-jurisdiction leaks before deploy rather than relying solely on hand-written unit tests.
- **Agentic Sub-Agent Attenuation:** When AI agents or automated runners invoke tools, Cedar policies enforce strictly attenuated sub-agent scopes per tool call.

## 3. Common Failure Modes

- **Silent Default Fallback:** Accepting `jurisdiction ?? "us"` when a tenant record is missing or malformed silently violates EU/GDPR or FedRAMP residency commitments.
- **Unclean Cache Keys:** Sharing CDN/KV cache keys across jurisdictions without prefixing `(jurisdiction, tenant_id)` leaks cross-region data even when origin storage is segregated.
- **Stale ReBAC Tuples:** Caching OpenFGA/SpiceDB group memberships without snapshot tokens allows recently revoked users to pass stale checks during the cache window.

## 4. Concrete Relevance to `developing-today/code`

- **Implemented Baseline:** Enforced in `pkgs/id/hosted-worker/src/{worker.ts,routing.ts,front-door-auth.ts}` (`712/712` unit tests PASS).
- **Wave 3 Entitlement Discipline:** When `fedramp` entitlement is rejected by the Cloudflare API on account `234b866b99ce2b142d7963d8d139cbfa`, the binding remains intentionally omitted so `blobsBindingFor()` fails closed cleanly (`#27686`).
- **Next Hardening Step:** Add a Cedar schema + `Cedar Analysis` CI gate covering jurisdiction routing, tenant isolation, and agent tool-call boundaries.

## 5. Primary Sources

- Gluu, _Cedar vs OpenFGA vs Rego: Policy Languages Compared_ (2026-12-06 — Cedar Analysis formal verification in CI/CD & AI agent authorization): https://gluu.org/topics/cedar-policy-languages
- Related catalog entries: [OpenFGA & Cedar Hybrid AuthZ](../software-tools/openfga-cedar-rebac-abac-hybrid.md), [Cloudflare `workerd`](../software-tools/cloudflare-workerd.md), [id-wants-protocol](../protocols-standards/id-wants-protocol.md)

## Change log

- r1 (2026-12-20): Active baseline entry covering `pkgs/id/hosted-worker/` front-door sanitization, `routing.ts`, and Wave 3 `fedramp` fail-closed handling.
- r2 (2026-12-20): Upgraded to `Deep Research Complete` in Lane 4 Batch 004 with 3-layer defense-in-depth framing, Cedar + `Cedar Analysis` formal CI verification, cache-key/ReBAC failure modes, and agentic scope attenuation.

### Layer 3: Formally Verifiable Policy Guardrails (Cedar + OpenFGA)

- **Single Binding Authority:** A single routing module (`routing.ts`) owns all raw Durable Object and R2 namespace bindings; business logic never holds raw storage handles directly.
- **Physical Bucket Segregation:** Per-user (`BLOBS_*`) and world-owned (`WORLD_BLOBS_*`) R2 buckets are physically separated per jurisdiction (`US`, `EU`, and `fedramp` where entitled). If an entitlement is absent from the deployment config, `blobsBindingFor()` refuses the request rather than falling back to a default US bucket.

### Layer 2: Sole-Owner Jurisdiction Routing

- **Unconditional Header Stripping:** The central front door strips all client-supplied internal routing/identity headers (`x-binding-id`, `x-jurisdiction`, `authorization`, `x-actor-*`) before invoking internal handlers, preventing header-smuggling privilege escalation.
- **Short-Lived Caller Proofs:** Service-to-service hops carry short-lived HMAC or Cloudflare Access JWT proofs bound to explicit audience and tenant scopes rather than static shared secrets.

### Layer 1: Front-Door Sanitization & Authenticated Context

## 2. Architecture & Defense-in-Depth Mechanics

In distributed edge + local-first platforms, upholding fail-closed invariants requires defense in depth across three layers: (1) **front-door header sanitization**, (2) **sole-owner jurisdiction routing** over raw storage bindings, and (3) **formally verifiable deny-by-default authorization policies** (such as CNCF Sandbox **Cedar** + **Cedar Analysis**).
**Fail-closed security** guarantees that any missing runtime binding, unsupported data-residency jurisdiction, unverified capability, absent caller credential, or mismatched tenant ID terminates in an explicit refusal (`401`/`403`/`503`)—with **zero silent fallback** to default, unrestricted, or cross-tenant namespaces.

# Fail-Closed Security, Formal Policy Verification & Jurisdiction Isolation

- **Slug:** `security-fail-closed-jurisdictions`
- Implemented in `pkgs/id/hosted-worker/src/{worker.ts,routing.ts,front-door-auth.ts,world-blob-plane.ts,capabilities.ts}` (covered by 92 `.test.ts` suites in `pkgs/id/hosted-worker/`).
- In Wave 3, missing `fedramp` entitlement (if rejected by Cloudflare API) remains omitted so `blobsBindingFor()` fails closed cleanly.

---

created: 2026-12-20
last-modified: 2026-12-20
revision: 2
---
