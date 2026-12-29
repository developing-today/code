# Supplement — Capability-Safe GraphQL, Depth/Complexity Budgets, and Persisted Queries

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track E record, §1.5 — [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Cells covered:** `E13`–`E15` (batch `21513-b13`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track E §1.5 recommends a minimal, capability-safe GraphQL surface over ID's graph layer rather than exposing an unconstrained ad-hoc GraphQL server. Because GraphQL (source S1) lets clients compose arbitrary nested selection sets in a single HTTP request, production GraphQL gateways require four explicit hardening controls before exposing them to untrusted peers or web clients: static complexity/depth budgets, batching against N+1 storms, Relay-style keyset connections, and persisted/trusted query documents.

## 2. Hardening controls for a capability-safe ID GraphQL surface

### 1. Static depth, alias, and cost budgets (OWASP GraphQL Cheat Sheet, source S3)

- **Attack vectors:** Cyclic graph traversals (`user { friends { friends { ... } } }`), alias amplification (`a1: heavyField a2: heavyField ... a500: heavyField`), and directive/batching floods can exhaust hub CPU and memory in a single tiny HTTP POST (source S3).
- **Pre-execution static budget:** Before invoking any resolver, compute a static cost upper bound from the parsed AST: reject queries exceeding `max_depth` (e.g., 6), `max_aliases` (e.g., 20), or `max_cost_units` (multiplying list `first`/`last` arguments by child subtree cost). Require explicit bounded `first`/`last` arguments on every list connection (e.g., `<= 100`).

### 2. Per-request DataLoader batching (source S2)

- Naive field-by-field GraphQL resolvers trigger the **N+1 query problem**, issuing one storage lookup per child edge. **DataLoader** (source S2) coalesces all key lookups scheduled within a single execution tick into one batched store query and memoizes results strictly within the lifetime of a single request.
- **Capability safety rule:** Every DataLoader cache MUST be instantiated **per request and per capability context** — never shared across requests or callers — so cached authorized nodes can never leak to another peer.

### 3. Relay Cursor Connections (source S4)

- Adopting the **Relay GraphQL Cursor Connections Specification** (`edges { cursor node }`, `pageInfo { hasNextPage endCursor }`, source S4) aligns GraphQL pagination 1-to-1 with ID's keyset-cursor backend (`#21519`), avoiding `OFFSET` scans and keeping forward/backward traversal stable under live graph mutations.

### 4. Trusted Documents / Persisted Queries (source S5)

- **Trusted Documents** (allowlisted persisted queries, source S5) compile and hash approved GraphQL documents at build time; at runtime, clients send only `{ documentId, variables }` rather than arbitrary query strings.
- **Benefit for ID:** Hosted hubs can require Trusted Documents on public/unauthenticated endpoints (eliminating arbitrary AST DoS and introspection scraping completely) while allowing ad-hoc budgeted GraphQL only for authenticated local developer shells.

## 3. Hardening Checklist for ID's GraphQL Gateway

| Threat                               | Defense                                                            | Grounded Source                  |
| ------------------------------------ | ------------------------------------------------------------------ | -------------------------------- |
| Cyclic depth / alias DoS             | Static AST `max_depth`, `max_aliases`, and cost analyzer           | OWASP GraphQL Cheat Sheet (S3)   |
| N+1 backend amplification            | Request-scoped, capability-isolated DataLoader batching            | GraphQL DataLoader (S2)          |
| Unbounded list / offset scans        | Mandatory bounded `first`/`last` + Relay Cursor Connections        | Relay Connections Spec (S4)      |
| Arbitrary query abuse on public hubs | Trusted Documents (hash allowlist) + disable public introspection  | Trusted Documents (S5)           |
| Unauthorized-node existence leak     | Mask unauthorized nullable fields as `null` with no existence hint | GraphQL Spec (S1) + Track C §2.2 |

## 4. Verified Primary Sources

- **S1:** GraphQL Foundation, _GraphQL Specification (October 2021)_ — <https://spec.graphql.org/October2021/>
- **S2:** GraphQL Foundation, _DataLoader: Batching and Caching Layer_ — <https://github.com/graphql/dataloader>
- **S3:** OWASP, _GraphQL Security Cheat Sheet_ — <https://cheatsheetseries.owasp.org/cheatsheets/GraphQL_Cheat_Sheet.html>
- **S4:** Relay, _GraphQL Cursor Connections Specification_ — <https://relay.dev/graphql/connections.htm>
- **S5:** Benjie Gillam, _Trusted Documents (Persisted Operations for GraphQL)_ — <https://benjie.dev/graphql/trusted-documents>
  | Threat | Defense | Grounded Source |
  |---|---|---|
  | Cyclic depth / alias DoS | Static AST `max_depth`, `max_aliases`, and cost analyzer | OWASP GraphQL Cheat Sheet (S3) |
  | N+1 backend amplification | Request-scoped, capability-isolated DataLoader batching | GraphQL DataLoader (S2) |
  | Unbounded list / offset scans | Mandatory bounded `first`/`last` + Relay Cursor Connections | Relay Connections Spec (S4) |
  | Arbitrary query abuse on public hubs | Trusted Documents (hash allowlist) + disable public introspection | Trusted Documents (S5) |
  | Unauthorized-node existence leak | Mask unauthorized nullable fields as `null` with no existence hint | GraphQL Spec (S1) + Track C §2.2 |
- **S1:** GraphQL Foundation, _GraphQL Specification (October 2021)_ — <https://spec.graphql.org/October2021/>
- **S2:** GraphQL Foundation, _DataLoader: Batching and Caching Layer_ — <https://github.com/graphql/dataloader>
- **S3:** OWASP, _GraphQL Security Cheat Sheet_ — <https://cheatsheetseries.owasp.org/cheatsheets/GraphQL_Cheat_Sheet.html>
- **S4:** Relay, _GraphQL Cursor Connections Specification_ — <https://relay.dev/graphql/connections.htm>
- **S5:** Benjie Gillam, _Trusted Documents (Persisted Operations for GraphQL)_ — <https://benjie.dev/graphql/trusted-documents>
