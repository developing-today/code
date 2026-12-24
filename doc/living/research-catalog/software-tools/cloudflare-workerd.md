# Cloudflare `workerd` & Durable Objects Platform

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#27686`, `#28444`, `#14866`, `#9935`
- **Related Entries:** [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md), [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`workerd` is Cloudflare's open-source V8 isolate runtime powering Workers, Durable Objects (single-threaded stateful actors with embedded SQLite), D1 (managed SQLite), R2 (S3-compatible object storage with jurisdiction constraints), KV, Queues, and Cron Triggers.

## 2. Architecture / Mechanics / Specification

- Stateless Workers handle edge routing, auth verification, and asset serving.
- SQLite-backed Durable Objects provide strongly consistent per-entity state and WebSocket hibernation.
- R2 buckets support jurisdiction headers (`eu`, `fedramp` where entitled) for regional data residency.
- Cron triggers run scheduled tasks inside Workers independent of host VMs.

## 3. State of the Art & Prior Art

Comparable to Fly.io Machines, Deno Deploy, and AWS Lambda + DynamoDB. Strengths: low cold starts, co-located DO SQLite + WebSockets, zero egress on R2. Limits: 10 GB per-DO SQLite/D1 practical shard cap, global RTT physics floor, and account-plan entitlements (e.g., Workers for Platforms dispatch namespaces require paid add-on).

## 4. Related Entities for Recursive Discovery

- Cloudflare Containers & Hyperdrive
- Cloudflare Workflows & Queues
- WebSocket Hibernation API
- Miniflare local simulation harness

## Supplemental: Relevance to `developing-today/code`

- Live account `234b866b99ce2b142d7963d8d139cbfa` runs 36 Workers (incl. `id-launchpad`, `id-explorer`, `atlas-search`, `fleet-hosted`, `pm-service`), 18 D1 DBs, 13 R2 buckets, 8 KV namespaces, and 3 Queues.
- `dispatch_namespaces` (Workers for Platforms) returned HTTP 403 `code 10121` — not enabled on this account.
- Wave 3 provisions `id-hosted-tenancy` D1, US/EU R2 buckets, and deploys `id-hosted-worker` (`#27686`).
