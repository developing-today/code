# Google Cloud SpannerCG (Spanner Code Graph): MIT-Licensed Multi-Repo Code Graph Indexer, SCIP & MCP Server on Spanner Enterprise & Spanner Omni (Dec 2026)

- **Slug**: `gcp-spannercg-open-source-spanner-code-graph-mcp-scip-and-omni-2026`
- **Lane**: `databases-authz-infra` (`lane4-b066`, single-file additive patch; pinned GCP / Cloudflare / Turso focus)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [Google Cloud Spanner Graph & ISO GQL: Multi-Shard Property Graph, Vector/Fulltext & Enterprise Edition Constraints (2026)](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
  - [Spanner Graph Algorithms, Data Boost GQL & CockroachDB Dec 2026 LTS Refresh](./spanner-graph-algorithms-data-boost-gql-and-cockroachdb-dec-2026-lts-refresh-2026.md)
  - [Spanner Omni Developer Edition vs. CockroachDB 26.4 Self-Hosted Eval for Fleet & Super](./spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super.md)
  - [Kuzu Archival: LadybugDB vs. HelixDB & SlateDB Embedded Graph (2026)](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)

## Executive Summary

On **December 19, 2026**, Google Cloud open-sourced **Spanner code graph (`SpannerCG`)**—an **MIT-licensed** code-graph indexer and **Model Context Protocol (MCP)** server (`@google-cloud/spannercg`, `cloudspannerecosystem/spannercg`) backed by **Google Cloud Spanner Graph** ([Google Cloud Blog — SpannerCG Announcement](https://cloud.google.com/blog/products/databases/cut-ai-coding-agent-token-costs-with-code-graphs-on-spanner)).

Instead of letting AI coding agents repeatedly burn 40%–60% of conversation turns and cached input tokens on `grep`, `find`, and full-file reads across large monorepos or microservices, `SpannerCG` parses syntax trees, symbol definitions, call paths, and cross-repository dependencies once in CI/CD into a shared Spanner Graph instance and serves deterministic multi-hop slices, caller chains, and blast-radius queries over MCP (`spannercg_explore`, `spannercg_list_repos`). In Google's internal A/B tests on large multi-file open-source repositories, `SpannerCG` cut coding-agent token usage by **up to 50%** and tool calls by **up to 65%** (vendor-reported; savings vary by codebase structure, language, reasoning effort, and harness limits) ([Google Cloud Blog](https://cloud.google.com/blog/products/databases/cut-ai-coding-agent-token-costs-with-code-graphs-on-spanner), [Tech Boss Analysis](https://www.techboss.app/en/academy/insights/ai-news-2026-12-21)).

For our `developing-today/code` monorepo, `Atlas`, and `Google Antigravity` / `Claude Code` / `Codex` agent workflows, `SpannerCG` is immediately actionable as a **reference Spanner Graph + MCP architecture**, while carrying two clear economic and language guardrails: (1) shared team deployment requires **Spanner Enterprise Edition** (typically autoscaling `1–3` nodes), whereas solo/local testing runs on **Spanner Omni Developer Edition** (90-day trial, Docker), and (2) compiler-verified `--scip` resolution covers **Rust, TypeScript/JS, Java, Kotlin, Go, Python, C/C++, C#, and Ruby**, while **Roc** is outside the built-in 35-language / SCIP matrix.

## Architecture & Workflow

### 1. CI/CD Indexing & Incremental Sync (Source Stays Local)

- **Data sovereignty**: Source files never leave the developer or CI/CD perimeter; parsing runs locally or in CI, pushing only structural graph metadata into the customer's private Spanner instance (supporting CMEK and regional residency) ([Google Cloud Blog](https://cloud.google.com/blog/products/databases/cut-ai-coding-agent-token-costs-with-code-graphs-on-spanner)).
- **Two-tier accuracy (35 languages vs. SCIP)**:
  - **Out-of-the-box**: Indexes **35 languages** (TypeScript, JavaScript, Python, Go, Rust, Java, C#, PHP, Ruby, C/C++, Swift, Kotlin, Dart, Solidity, Terraform/OpenTofu, Vue, Svelte, Astro, etc.) into a unified multi-language graph using best-effort name resolution ([Tech Boss Analysis](https://www.techboss.app/en/academy/insights/ai-news-2026-12-21)).
  - **Compiler-verified `--scip`**: Optionally ingests CI-generated **SCIP** index files (`--scip path/to/index.scip`) for compiler-verified references across **TypeScript/JavaScript, Python, Java, Kotlin, C#, Go, Rust, Ruby, and C/C++** ([Barmy Field Notes Checklist](https://medium.com/@barmyfieldnotes/googles-spannercg-claims-up-to-50-fewer-coding-agent-tokens-measure-these-5-things-before-you-60c98035eebd)).
- **CLI & repo config**: Requires **Node.js `22.16+`**. Platform teams run `npm install -g @google-cloud/spannercg`, `gcloud auth application-default login`, `spannercg setup`, `spannercg census`, and `spannercg index --scip ...`, committing only a lightweight `spannercg.json` (repo ID + exclude rules, zero cloud coordinates), then running `spannercg sync --scip ...` on PR merges (or deploying via the bundled Terraform template).

### 2. Native Agent Plugins & Zero-Checkout Cross-Repo MCP

| Coding Agent / Harness                                | Official Integration Path                                                                                     | Notes                                                                          |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| **Google Antigravity**                                | `agy plugin install https://github.com/cloudspannerecosystem/spannercg/plugin`                                | First-party plugin; connects to team Spanner instance via `"Set up SpannerCG"` |
| **Claude Code**                                       | `claude plugin marketplace add cloudspannerecosystem/spannercg` + `claude plugin install spannercg@spannercg` | Native marketplace plugin                                                      |
| **OpenAI Codex**                                      | `codex plugin marketplace add cloudspannerecosystem/spannercg` + `codex plugin add spannercg@spannercg`       | Native marketplace plugin                                                      |
| **Cursor / Gemini CLI / opencode / Kiro / Other MCP** | `npm install -g @google-cloud/spannercg` + `spannercg connect`                                                | Standard MCP server exposing `spannercg_explore` and `spannercg_list_repos`    |

- **Zero-checkout cross-repo navigation**: Because multiple repositories share one Spanner Graph, an agent editing a frontend or gateway repo can traverse callers and test suites in downstream microservices that are not even checked out locally.

## Deployment Modes, Cost & Operational Trade-Offs

| Dimension              | Shared Team (Cloud Spanner Enterprise)                                                                        | Local Solo Eval (Spanner Omni Developer)                                              | Embedded Local Graph Alternative (e.g., LadybugDB / HelixDB / SQLite)                    |
| ---------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| **Backend**            | Google Cloud Spanner **Enterprise Edition** (autoscaling `1–3` nodes typical)                                 | **Spanner Omni Developer Edition** in Docker (90-day trial)                           | In-process / local container (zero cloud node cost)                                      |
| **Hardware / Prereqs** | GCP project + Spanner Enterprise billing + CI sync runner                                                     | Docker with `4` CPUs / ~`16 GB` RAM recommended (`--cpus=2` min) + Node `22.16+`      | Minimal local RAM/disk                                                                   |
| **Best Fit**           | Large orgs (100s of devs, many microservices) where cached-token savings exceed Spanner Enterprise node spend | Solo/small-team evaluation or homelab testing before committing to Spanner Enterprise | Small/single-repo teams or custom languages (e.g., Roc) needing zero-cost local indexing |

## Failure Modes, Guardrails & Evidence Boundaries

1. **Spanner Enterprise Edition TCO trap**: While `SpannerCG` is MIT-licensed, Spanner Graph requires **Spanner Enterprise Edition** (1–3 autoscaled nodes + storage + CI SCIP indexing time). For a solo developer or small team, continuous Spanner Enterprise node spend can easily exceed the LLM token savings unless run strictly on GCP credits or burst/dev instances ([Barmy Field Notes](https://medium.com/@barmyfieldnotes/googles-spannercg-claims-up-to-50-fewer-coding-agent-tokens-measure-these-5-things-before-you-60c98035eebd)).
2. **Stale-graph drift**: If `spannercg sync` is not wired into CI/CD on every merge, agents silently query yesterday's call graph and make outdated edits.
3. **Best-effort vs. SCIP precision**: Without `--scip` (or for languages outside the 9 SCIP-verified languages, notably **Roc**), `SpannerCG` falls back to name-based matching, which can miss trait/interface dispatch or misattribute overloaded symbols.
4. **Evidence vs. speculation**: Architecture, MIT license, Node `22.16+` requirement, CLI commands, plugin install commands, 35-language / 9-SCIP-language split, Spanner Enterprise + Spanner Omni Developer Edition (90-day) paths, and vendor-reported "up to 50% fewer tokens / 65% fewer tool calls" A/B ranges are verified from the Dec 19, 2026 Google Cloud Blog post and independent reviews. Real-world token savings and monthly Spanner Enterprise dollar cost on `developing-today/code` (heavy Rust + TypeScript + Java + Roc) remain unmeasured until benchmarked.

## Cross-Platform, Wasm & Android Implications

- **Android (`pkgs/id/android`) & Multi-Language Monorepo**: Because both **Rust** (`rust-analyzer scip`), **TypeScript/JS** (`scip-typescript`), and **Java/Kotlin** (`scip-java`) are in `SpannerCG`'s compiler-verified `--scip` tier, a single graph can trace cross-boundary changes across `pkgs/id` Rust crates, `hosted-worker` TypeScript, and `pkgs/id/android` Java/Kotlin—while keeping **Roc** packages indexed separately or via custom SCIP emission.
- **No Wasm runtime dependency**: `SpannerCG` runs as a Node.js `22.16+` CLI/MCP server talking to Spanner over gRPC/REST; it does not require Wasm or mobile runtime embedding.

## Concrete Relevance to Our Projects

- **`developing-today/code` & Multi-Lane Agents**: Our repo already has heavy multi-lane agent activity (`Lane A/B/C`, `id-sync` crate audits, `spec-drift`, `Research Library`). Testing `SpannerCG` locally on **Spanner Omni Developer Edition** (on the homelab Threadripper node with 4+ CPUs / 16 GB RAM) against `pkgs/id` Rust + TypeScript + Java SCIP indexes is a zero-cloud-cost way to measure actual token reduction before deciding whether to spend GCP credits on Spanner Enterprise or mirror the `spannercg_explore` MCP pattern on an embedded graph (`LadybugDB` / `Turso`).
- **`Atlas` & Graph-Backed Agent Context**: `SpannerCG`'s separation of (a) deterministic CI graph extraction (`census` -> `index` -> `sync`) and (b) narrow MCP graph-slice queries (`spannercg_explore`) is a clean blueprint for `Atlas` knowledge-graph retrieval.

## Newly Queued Follow-Ups (`lane4-b067+`)

- `turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026` (`r2` candidate — Turso `0.8.4` Nov 2026 Rust SQLite rewrite, `BEGIN CONCURRENT` MVCC 4× write throughput, `--experimental-encryption` hex vs. Turso Cloud BYOK base64).
- `cloudflare-durable-objects-dec-2026-sync-sqlite-tracing-removal-and-r2-incident-resilience-2026` (`r2` candidate — Dec 15, 2026 Workers tracing change dropping synchronous DO SQLite/KV spans + Dec 1 R2 Eastern NA upload outage retry patterns).
- `gcp-cloud-sql-postgresql-19-and-spanner-dec-2026-default-txn-controls-2026` (`r2` candidate — Cloud SQL PostgreSQL 19 availability and Dec 16, 2026 Spanner database-wide default transaction controls).

## Citations

- [Google Cloud Blog — Cut AI coding agent token costs with code graphs on Spanner (Charlie Qian & Piyush Mathur, Dec 19, 2026)](https://cloud.google.com/blog/products/databases/cut-ai-coding-agent-token-costs-with-code-graphs-on-spanner)
- [Tech Boss — Google Cloud open-sources SpannerCG (Dec 21, 2026)](https://www.techboss.app/en/academy/insights/ai-news-2026-12-21)
- [Barmy Field Notes — Google's SpannerCG Claims Up to 50% Fewer Coding-Agent Tokens: Measure These 5 Things Before You Install It (Dec 21, 2026)](https://medium.com/@barmyfieldnotes/googles-spannercg-claims-up-to-50-fewer-coding-agent-tokens-measure-these-5-things-before-you-60c98035eebd)
