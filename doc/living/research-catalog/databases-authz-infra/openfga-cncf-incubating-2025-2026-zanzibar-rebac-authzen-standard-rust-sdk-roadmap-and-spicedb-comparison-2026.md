---
slug: openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026
title: "OpenFGA (CNCF Incubating, Nov 2025 – Dec 2026): Zanzibar ReBAC Governance, AuthZen Interoperability, Rust SDK Roadmap & SpiceDB Architectural Comparison"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - openfga-vs-spicedb-authzen-eval-for-fleet-and-super.md
  - spicedb-145-to-152-and-authzed-materialize-2025-2026-zanzibar-rebac-spanner-cockroachdb-expiration-and-reverse-index-pushdown-2026.md
---

# `OpenFGA` (`CNCF Incubating`, Nov 2025 – Dec 2026): Zanzibar ReBAC Governance, `AuthZen` Interoperability, Rust SDK Roadmap & `SpiceDB` Architectural Comparison

## Summary

**`OpenFGA`** graduated to **CNCF Incubating** status on **November 11, 2025** (`4,300+` GitHub stars, `96` contributors), cementing its position as the primary vendor-neutral, open-governance Zanzibar ReBAC engine alongside AuthZed's `SpiceDB`. Its 2025–2026 trajectory centers on **continuous authorization testing** in CI/CD (`FGA` CLI + GitHub Actions), **OpenID `AuthZen`** standard interoperability, and expanding official SDKs (including **Rust**, Ruby, and PHP).

## Architecture & `OpenFGA` vs. `SpiceDB` Comparison

| Dimension                      | `OpenFGA` (`CNCF Incubating`)                                                | `SpiceDB` (`AuthZed`)                                                        |
| :----------------------------- | :--------------------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| **Governance**                 | CNCF Incubating (vendor-neutral)                                             | Apache-2.0 open source, AuthZed-stewarded                                    |
| **Consistency / Multi-Region** | Postgres/MySQL/SQLite; simpler single-region default                         | Native `ZedToken` New-Enemy protection on `Spanner`/`CockroachDB`/`Postgres` |
| **SQL / Search Push-Down**     | Standard `ListObjects` API                                                   | `AuthZed Materialize` pre-computed reverse-index streaming                   |
| **Standards & CI**             | OpenID **`AuthZen`** roadmap; strong GitHub Actions continuous AuthZ testing | Native relationship expiration (`v1.45+`), `LookupResources2`                |

## Design Trade-Offs & Failure Modes

- **Multi-Region Consistency Gap**: Teams running global active-active clusters or requiring strict `ZedToken`-style causal freshness across Spanner/CockroachDB generally find `SpiceDB` stronger out of the box, whereas teams prioritizing CNCF governance and `AuthZen` API portability favor `OpenFGA`.

## Concrete Relevance to `developing-today/code`

- **ReBAC Vendor-Neutrality Check**: Run a **[side-by-side `OpenFGA` (`AuthZen` + CI testing) vs. `SpiceDB` (`ZedToken` + `Materialize`) evaluation for `Fleet` & `Super`](openfga-vs-spicedb-authzen-eval-for-fleet-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `OpenFGA` CNCF Incubating promotion (Nov 11, 2025, `4,300+` stars, `96` contributors), Rust/Ruby/PHP SDK roadmap, `AuthZen` standard alignment, continuous AuthZ CI/CD testing, and `OpenFGA 1.8.0+` server chunking support are verified directly from `daily.dev` (CNCF announcement), `camel.apache.org`, and `summary.ecosyste.ms` (Dec 15, 2026).

## Primary Citations

- [CNCF / Daily.dev — `OpenFGA` Becomes a CNCF Incubating Project (Nov 11, 2025)](https://daily.dev/posts/openfga-becomes-a-cncf-incubating-project-h2sgysikw)
- [Apache Camel Docs — `OpenFGA` Component (`1.8.0+` Server Mode)](https://camel.apache.org/components/next/openfga-component.html)
- [Ecosyste.ms — `openfga` CNCF Incubation Status Summary (Dec 15, 2026)](https://summary.ecosyste.ms/projects/395996)
