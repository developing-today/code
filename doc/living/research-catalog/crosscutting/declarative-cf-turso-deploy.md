# Declarative Cloudflare & Turso Deployment

- **Status:** `Active Baseline`
- **Category:** `crosscutting`
- **Tracking Issue(s):** `#27686`, `#8805`, `#25896`, `#4988`
- **Related Entries:** [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`turso-libsql.md`](../software-tools/turso-libsql.md), [`version-algebra-git-tags.md`](../topics-concepts/version-algebra-git-tags.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Infrastructure-as-code discipline keeping every Cloudflare Worker, D1 database, R2 bucket, KV namespace, Queue, Cron Trigger, and Turso database declaratively tracked in version control with zero committed secrets and reproducible smoke checks.

## 2. Architecture / Mechanics / Specification

- Every scheduled trigger (including Cloudflare Worker `triggers.crons` on Surface 7) must be registered in `doc/fleet-schedule-registry.md` in the same PR.
- Secret values are never stored in git; bindings and required secret names are documented explicitly.
- Provisioning records real resource IDs (no stale placeholder UUIDs) and verifies live endpoints post-deploy.

## 3. State of the Art & Prior Art

Comparable to OpenTofu/Terraform Cloudflare provider, Wrangler configs, and Pulumi.

## 4. Related Entities for Recursive Discovery

- OpenTofu Cloudflare provider state management
- GitHub Actions OIDC ephemeral deploy credentials

## Supplemental: Relevance to `developing-today/code`

- `pkgs/id/hosted-worker/wrangler.toml` and `doc/fleet-schedule-registry.md` Surface 7 are synced in Wave 3 when `id-hosted-worker` goes live.
- Turso automation remains `BLOCKED` on missing `TURSO_API_TOKEN`/`TURSO_AUTH_TOKEN`/`LIBSQL_AUTH_TOKEN` in this VM.
