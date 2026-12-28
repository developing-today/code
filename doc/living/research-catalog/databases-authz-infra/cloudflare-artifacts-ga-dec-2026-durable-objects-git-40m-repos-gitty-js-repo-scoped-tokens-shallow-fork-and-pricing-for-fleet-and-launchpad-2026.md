# Cloudflare Artifacts GA (Dec 10, 2026): 40M+ Git Repos on SQLite Durable Objects, `gitty-js` Zig-to-TypeScript Rewrite, Repo-Scoped Tokens, Shallow Fork & Pricing for Fleet and Launchpad (2026)

- **Slug**: `cloudflare-artifacts-ga-dec-2026-durable-objects-git-40m-repos-gitty-js-repo-scoped-tokens-shallow-fork-and-pricing-for-fleet-and-launchpad-2026`
- **Category**: Edge Databases, Stateful Compute (Durable Objects), Git Infrastructure & AuthZ Boundaries
- **Lane**: `databases-authz-infra` (Lane 4, batch `b145`)
- **Status**: `r1` (researched)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-06-28`
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [What we learned from scaling Git to 40 million repos in 3 months](https://blog.cloudflare.com/scaling-artifacts-to-40-million-repos/) (Cloudflare Blog, Dec 10, 2026 — Dina Kozlov, Zebulon Piasecki, Dhruvil Moradiya)
  - [Cloudflare Durable Objects Tag Index (Artifacts GA, Spend Management, Deno joining Cloudflare, Containers snapshots)](https://blog.cloudflare.com/tag/durable-objects/) (Cloudflare Blog, Oct–Dec 2026)
  - [Zebulon Piasecki Author Archive — Artifacts Open Beta (Oct 1, 2026) & GA (Dec 10, 2026)](https://blog.cloudflare.com/author/zeb/)

## 1. Executive Summary

On **December 10, 2026**, Cloudflare promoted **Cloudflare Artifacts**—its Git hosting primitive built for AI agents and multi-tenant developer platforms—to **General Availability (GA)**, including a **Workers Free tier**, after scaling past **40 million Git repositories in three months** since its October 1, 2026 open beta ([Cloudflare Blog](https://blog.cloudflare.com/scaling-artifacts-to-40-million-repos/), [Author Archive](https://blog.cloudflare.com/author/zeb/)).

Architecturally, Artifacts is a flagship production validation of **one-SQLite-Durable-Object-per-tenant** design at tens-of-millions scale:

- **Compute-attached SQLite per repo**: Every Artifacts repository is its own **Durable Object** backed by embedded SQLite attached directly to compute.
- **Zero-copy atomic push visibility**: Incoming pack/object rows are written as hidden during an in-flight push so concurrent readers never observe partial state; after integrity verification, rows flip to visible in batches without copying file data again.
- **Zero-migration engine swap (Zig → TypeScript `gitty-js`)**: Cloudflare rewrote its Git engine from Zig to TypeScript (`gitty-js`), ran both engines side by side behind a per-operation feature flag, and cut over tens of millions of repositories with **zero data migration**, unifying the service into a single language.
- **AuthZ & multi-tenant primitives**: Short-lived **repo-scoped tokens** (hundreds of millions minted monthly—making auth the second busiest operation behind reads), **jurisdictional data residency** (pinning a namespace to EU or U.S. pins every repo Durable Object to that jurisdiction), **local dev event-driven Workflows** (`git push` triggers), and a new **`shallow-fork`** REST API for stamping out template repos without copying commit history.

## 2. Architecture & Engineering Trade-Offs

### 2.1 One Durable Object per Git Repository

- **Isolation & Locality**: Mapping each repository to a dedicated Durable Object with embedded SQLite isolates write contention per repository (no shared multi-tenant database lock bottleneck) and inherits Durable Object jurisdictional placement: pinning an Artifacts namespace to the **EU** or **U.S.** ensures every repository Durable Object in that namespace lives and processes data within that jurisdiction ([Cloudflare Blog](https://blog.cloudflare.com/scaling-artifacts-to-40-million-repos/)).
- **Atomic Push Protocol via Row-Visibility Flags**: Rather than staging incoming pushes to a separate blob store and copying them into place on commit, Artifacts writes incoming rows directly into the repo's SQLite store marked **hidden**. Readers ignore hidden rows during the push; once all data arrives and passes verification for missing or corrupted objects, rows are flipped to **visible** in batches without recopying payload bytes.
- **Trade-Off**: This single-writer-per-repo model scales horizontally across tens of millions of small/ephemeral agent repos, but—like all Durable Object SQLite workloads—is bounded by per-object storage limits (Free tier explicitly caps repos at `32 MB` per repo) and single-actor throughput for ultra-hot monorepos.

### 2.2 Rewriting the Git Engine from Zig to TypeScript (`gitty-js`)

- **Rollout Pattern**: Cloudflare shipped the original Zig Git engine and the new TypeScript engine (**`gitty-js`**) side by side behind a feature flag evaluated on every Git operation, cutting over tens of millions of live repositories without a data migration.
- **Operational Takeaway**: Keeping the on-disk SQLite schema stable across both engines decoupled storage layout from compute language, allowing a single-language TypeScript operational surface across Workers + Durable Objects without breaking active repositories.

### 2.3 Least-Privilege AuthZ at Scale: Repo-Scoped Tokens

- **Threat Model**: When ephemeral AI sandboxes clone and push code, handing a sandbox an account-wide or namespace-wide credential creates a severe blast radius.
- **Design**: Artifacts mints **short-lived, repo-scoped tokens** locked to a single repository and nothing else. Cloudflare reports minting **hundreds of millions** of these tokens per month, making auth the **second busiest operation behind reads** ([Cloudflare Blog](https://blog.cloudflare.com/scaling-artifacts-to-40-million-repos/)).

### 2.4 Local Dev Workflows & Shallow Fork API

- **Local Event-Driven Workflows**: Developers can test event-driven **Cloudflare Workflows** (e.g., build or code-review agents triggered on `git push`) locally using the exact trigger-event configuration deployed to production.
- **Shallow Fork (`shallow-fork`)**: Standard Git forks clone full commit history, branches, and tags. Artifacts adds `POST /client/v4/accounts/$ACCOUNT_ID/artifacts/namespaces/$NAMESPACE/repos/<repo>/shallow-fork` (passing `source.namespace`, `source.name`, and `commit`) to instantiate a fresh repository from a starter template commit without inheriting template history.

## 3. GA Pricing & Quotas (Dec 10, 2026)

| Dimension                        | Workers Free                            | Workers Paid                                                              |
| :------------------------------- | :-------------------------------------- | :------------------------------------------------------------------------ |
| **Operations**                   | `1,000` / day                           | First `10,000` / mo included + `\$0.15` per additional `1,000` operations |
| **Storage**                      | `100 MB` total (up to `32 MB` per repo) | First `1 GB` / mo included + `\$0.50` per additional `GB-mo`              |
| **Repositories** _(coming soon)_ | Up to `1,000` repositories              | First `100,000` / mo included + `\$0.01` per additional repository        |

_Source_: [Cloudflare Blog — Scaling Artifacts to 40 million repos](https://blog.cloudflare.com/scaling-artifacts-to-40-million-repos/) (Dec 10, 2026).

**Cost & Failure-Mode Caution**: On Workers Paid, `\$0.15` per `1,000` operations (`\$150` per million operations) and `\$0.50/GB-mo` storage are far pricier per-GB than raw Cloudflare R2 (`\$0.015/GB-mo`), and repo-scoped token minting + polling loops can rapidly rack up operation counts if agents poll Git endpoints aggressively instead of subscribing to push-triggered Workflows. Pair any multi-tenant Artifacts deployment with Cloudflare's **Spend Management** opt-in spending caps for Workers and Durable Objects (announced Nov 13, 2026) ([Cloudflare Durable Objects Tag](https://blog.cloudflare.com/tag/durable-objects/)).

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `launchpad` & `super`)

1. **Reference Pattern for Per-Tenant SQLite State (`id` / `launchpad`)**: Artifacts' hidden-row batch-visibility commit pattern in Durable Object SQLite is directly reusable for multi-chunk uploads, patch-series ingestion, or agent workspace sync in `launchpad` and `id` without double-copying blobs.
2. **Short-Lived Capability Tokens (`id` / `fleet` AuthZ)**: Artifacts confirms that ephemeral sandboxes/agents drive massive token-minting volume (second only to reads). For `fleet` and `id` delegation/capability architecture, keep token minting stateless or edge-local and strictly scoped to a single resource/repo with short TTLs.
3. **Agent Sandbox Git Hosting & Starter Templates (`launchpad` / ROC Arcade)**: `shallow-fork` + `git push` Workflow triggers + repo-scoped tokens form a clean turn-key pattern for spinning up isolated user/agent scratch repos (e.g., starter templates for ROC Arcade or Launchpad workspaces) without running a self-hosted Gitea/GitLab cluster—while keeping large binary/Nix artifacts on **Cloudflare R2** rather than inside Artifacts' `\$0.50/GB-mo` storage tier.
4. **Zero-Migration Engine Evolution**: Running old and new execution engines behind a per-operation feature flag over a shared SQLite schema is a practical template for evolving Rust/Zig/Wasm engines inside `id` and `fleet` without downtime migrations.

## 5. Verification & Epistemic Notes

- **Verified Facts**: GA date (Dec 10, 2026), open beta date (Oct 1, 2026), 40M+ repo scale in 3 months, one-Durable-Object-per-repo SQLite architecture, hidden-to-visible batch push commit design, Zig-to-TypeScript (`gitty-js`) feature-flagged cutover without data migration, hundreds of millions of monthly repo-scoped tokens (2nd busiest op behind reads), EU/U.S. namespace jurisdiction pinning, local Workflow `git push` trigger testing, `shallow-fork` API path, and exact Workers Free/Paid pricing figures are verified directly from [Cloudflare Blog](https://blog.cloudflare.com/scaling-artifacts-to-40-million-repos/) and [Cloudflare Durable Objects Tag](https://blog.cloudflare.com/tag/durable-objects/).
- **Vendor-Reported Claims**: Scale figure (`40 million repos in 3 months`) and auth operation volume (`hundreds of millions` of tokens/month) are Cloudflare's first-party engineering blog claims.

## 6. Related Catalog Entries

- [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Containers Durable Object API, Sandboxes 1.0 & Workers VPC Mesh Networks](./cloudflare-containers-durable-object-api-sandboxes-10-and-workers-vpc-mesh-networks-for-fleet-and-homelab-2026.md)
- [Cloudflare Workflows GA (2025–2026) vs. Temporal, Restate & DBOS](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)
- [Cloudflare R2 2025–2027 Pricing Shift & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [Cloudflare Dec 2026: workerd S3 Durable Objects Clustering & Inbound UDP Workers](./cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md)
- [Restate 1.4–1.8 & Dec 2026 Durable Actors vs. Cloudflare Durable Objects & Workflows](./restate-14-to-18-and-dec-2026-durable-actors-sqlite-virtual-queue-scheduler-bsl11-and-sandbox-composition-vs-cloudflare-durable-objects-and-workflows-for-fleet-and-launchpad-2026.md)

## 7. Follow-Up Research Queue

1. **Cloudflare Spend Management (Nov 13, 2026) & FOCUS Metering Pipeline**: Deep dive into opt-in runtime spending caps for Workers and Durable Objects and how the real-time metering pipeline enforces caps without runaway billing.
2. **Deno Joining Cloudflare (Oct 9, 2026) — Self-Hosting Workers & Durable Objects**: Audit what self-hostable Workers + Durable Objects primitives mean for homelab / Talos / Fleet parity with Cloudflare edge deployments.
3. **CockroachDB `26.4` Post-Quantum Hybrid TLS (`X25519MLKEM768` GA, Dec 4–9, 2026) & Cockroach Aegis MCP Observability (Dec 15, 2026)**: Cover CNSA 2.0 / NIST FIPS 203 ML-KEM hybrid key exchange defaults, AES-256 at-rest migration, and read-only MCP diagnostics (`https://aegis.crdb.dev/mcp`).
