# Fail-Closed Security & Jurisdiction Isolation

- **Status:** `Active Baseline`
- **Category:** `crosscutting`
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

- Implemented in `pkgs/id/hosted-worker/src/{worker.ts,routing.ts,front-door-auth.ts,world-blob-plane.ts,capabilities.ts}` (covered by 92 `.test.ts` suites in `pkgs/id/hosted-worker/`).
- In Wave 3, missing `fedramp` entitlement (if rejected by Cloudflare API) remains omitted so `blobsBindingFor()` fails closed cleanly.
