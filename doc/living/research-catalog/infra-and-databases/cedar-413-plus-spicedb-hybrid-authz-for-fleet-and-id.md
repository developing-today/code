---
slug: cedar-413-plus-spicedb-hybrid-authz-for-fleet-and-id
title: "Evaluating Embedded Rust Cedar 4.13 + SpiceDB Hybrid AuthZ for Fleet & id"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - cedar-413-vs-openfga-121-and-opa-formal-verification-rebac-abac-2026.md
---

# Evaluating Embedded Rust `Cedar 4.13` + `SpiceDB` Hybrid AuthZ for `Fleet` & `id`

## Starter Summary

Explores combining [embedded Rust `Cedar 4.13` (Lean-verified ABAC + `Cedar Analysis` CI diffs)](cedar-413-vs-openfga-121-and-opa-formal-verification-rebac-abac-2026.md) with `SpiceDB` ReBAC for `Fleet` tool-call policies and `id` edge authorization.

## Key Questions for `r2` Promotion

1. **Wasm Edge Size**: Measure `cedar-policy` compiled to `wasm32-unknown-unknown` for Cloudflare Workers.
2. **CI Guardrails**: Integrate `Cedar Analysis` in GitHub Actions to flag any policy PR that broadens access.

## Primary Citations

- [Gluu — `Cedar` vs. `OpenFGA` vs. `Rego` (Dec 6, 2026)](https://gluu.org/topics/cedar-policy-languages)
