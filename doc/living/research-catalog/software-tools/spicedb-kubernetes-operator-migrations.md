---
slug: spicedb-kubernetes-operator-migrations
title: "SpiceDB Kubernetes Operator & Zero-Downtime ReBAC Datastore Migrations"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - spicedb-authzed-spanner-rebac-consistency.md
---

# SpiceDB Kubernetes Operator & Zero-Downtime ReBAC Datastore Migrations

## Starter Summary

The official **SpiceDB Kubernetes Operator** manages `SpiceDBCluster` custom resources, automating zero-downtime datastore schema migrations across PostgreSQL, CockroachDB, MySQL, and Spanner alongside release-channel upgrades for [SpiceDB](spicedb-authzed-spanner-rebac-consistency.md).

## Key Questions for `r2` Promotion

1. **Migration State Machine**: How does the operator sequence multi-phase datastore migrations and rollback safely without breaking in-flight `CheckPermission` ZedToken reads?
2. **Dispatch Mesh & Sizing**: How should consistent-hash dispatch peering, HPA scaling, and memory caches be tuned on a 3-node bare-metal Talos/Cozystack Kubernetes cluster?
3. **CI/CD Integration**: Best practices for gating `SpiceDBCluster` schema updates on `zed validate` + assertion suites in GitOps/Flux pipelines.

## Primary Citations

- [SpiceDB Official Overview & Operator](https://authzed.com/spicedb)
