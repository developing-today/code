# Supplement — Secondary Covering Indexes, Keyset Pagination, and Zero-Leak Capability-Filtered Query Plans

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track C record, §1.4 & §2.2 — [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Cells covered:** `C13`–`C15` (batch `21513-b13`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track C §1.4 targets TB-scale graph pagination and secondary covering indexes (with the first keyset-cursor slice recently landed in `#21519`), while §2.2 mandates **zero-leak capability-filtered query evaluation**. Database engines have well-documented pitfalls at the exact intersection of pagination, index-only scans, and row-level authorization — especially **non-leakproof predicate reordering** — that ID's `GraphQueryIR` planner must prevent by construction.

## 2. Keyset (seek) pagination & covering indexes at TB scale

### Why `OFFSET` fails (source S1)

- `OFFSET N LIMIT K` forces the engine to scan and discard $N$ rows before returning $K$, degrading linearly $O(N + K)$ as users page deeper (source S1).
- Under concurrent writes, `OFFSET` silently skips or duplicates rows whenever an earlier item is inserted or deleted between page requests.
- **Keyset pagination (`WHERE (sort_key, tie_breaker_id) > ($last_key, $last_id) ORDER BY sort_key, tie_breaker_id LIMIT K`):** Jumps directly to the next B-tree leaf in $O(\log M + K)$ time regardless of depth and stays stable under concurrent inserts (source S1).

### Index-only covering scans (PostgreSQL & SQLite, sources S2, S4)

- A **covering index** includes all columns referenced by a query's `WHERE`, `ORDER BY`, and `SELECT` clauses (via composite keys or PostgreSQL `INCLUDE` payload columns), allowing the planner to answer the query from the index alone without random heap-table lookups (sources S2, S4).
- **ID graph implication:** Defining covering indexes over `(namespace_id, predicate, sort_key, node_id)` with `INCLUDE (cap_scope_id, summary_digest)` lets high-fan-out feeds and list views avoid hydrating full node payloads for filtered-out rows.

## 3. Zero-leak capability-filtered query evaluation (sources S3, S5)

PostgreSQL's Row-Level Security (RLS, source S3) and `LEAKPROOF` function contract (source S5) expose a subtle attack class whenever user-supplied predicates run alongside security policies:

- **The predicate-reordering side channel:** If a query planner evaluates a user-supplied expression (such as `1 / (secret_balance - 42)` or a costly regex) _before_ the capability filter because the optimizer estimates lower cost, a division-by-zero error or timing spike leaks the exact value of an **unauthorized** row (sources S3, S5).
- **Mandatory planner invariants for ID's `GraphQueryIR`:**
  1. **Security barrier before user predicates:** Capability-scope filtering MUST act as an optimization barrier; user expressions that can trap, error, or vary wildly in runtime (anything non-`LEAKPROOF`) MUST NEVER be pushed below the capability filter.
  2. **Filter before `COUNT`, `EXISTS`, `GROUP BY`, `SORT`, and `LIMIT`:** Never compute total counts or cursor boundaries over unfiltered rows; unauthorized nodes must be indistinguishable from non-existent nodes.
  3. **Opaque, capability-bound cursors:** Keyset cursors returned to clients should be authenticated (MAC/AEAD bound to the caller's session/capability digest) so a peer cannot forge a cursor to probe sort keys of unauthorized records.

## 4. Query-Plan Safety Matrix

| Operation                | Unsafe Pattern                            | Zero-Leak `GraphQueryIR` Rule                               |
| ------------------------ | ----------------------------------------- | ----------------------------------------------------------- |
| Deep pagination          | `OFFSET 100000 LIMIT 50`                  | Authenticated keyset cursor `(sort_key, node_id)` (S1)      |
| Feed projection          | Full-node heap fetch before filter        | Covering index including `cap_scope_id` (S2, S4)            |
| User filter expression   | Optimizer pushes user predicate below ACL | Only verified `LEAKPROOF` index keys cross barrier (S3, S5) |
| Missing vs. unauthorized | `403 Forbidden` vs. `404 Not Found`       | Identical empty/not-found response inside query results     |

## 5. Verified Primary Sources

- **S1:** Markus Winand, _Use The Index, Luke — We Need Tooling for Keyset Pagination (No Offset)_ — <https://use-the-index-luke.com/no-offset>
- **S2:** PostgreSQL Documentation, _Index-Only Scans and Covering Indexes_ — <https://www.postgresql.org/docs/current/indexes-index-only-scans.html>
- **S3:** PostgreSQL Documentation, _Row Security Policies (RLS)_ — <https://www.postgresql.org/docs/current/ddl-rowsecurity.html>
- **S4:** SQLite Documentation, _Query Planning & Covering Indexes_ — <https://www.sqlite.org/queryplanner.html>
- **S5:** PostgreSQL Documentation, _`CREATE FUNCTION` (`LEAKPROOF` Optimization Barrier)_ — <https://www.postgresql.org/docs/current/sql-createfunction.html>
- **The predicate-reordering side channel:** If a query planner evaluates a user-supplied expression (such as `1 / (secret_balance - 42)` or a costly regex) _before_ the capability filter because the optimizer estimates lower cost, a division-by-zero error or timing spike leaks the exact value of an **unauthorized** row (sources S3, S5).
  | Operation | Unsafe Pattern | Zero-Leak `GraphQueryIR` Rule |
  |---|---|---|
  | Deep pagination | `OFFSET 100000 LIMIT 50` | Authenticated keyset cursor `(sort_key, node_id)` (S1) |
  | Feed projection | Full-node heap fetch before filter | Covering index including `cap_scope_id` (S2, S4) |
  | User filter expression | Optimizer pushes user predicate below ACL | Only verified `LEAKPROOF` index keys cross barrier (S3, S5) |
  | Missing vs. unauthorized | `403 Forbidden` vs. `404 Not Found` | Identical empty/not-found response inside query results |
- **S1:** Markus Winand, _Use The Index, Luke — We Need Tooling for Keyset Pagination (No Offset)_ — <https://use-the-index-luke.com/no-offset>
- **S2:** PostgreSQL Documentation, _Index-Only Scans and Covering Indexes_ — <https://www.postgresql.org/docs/current/indexes-index-only-scans.html>
- **S3:** PostgreSQL Documentation, _Row Security Policies (RLS)_ — <https://www.postgresql.org/docs/current/ddl-rowsecurity.html>
- **S4:** SQLite Documentation, _Query Planning & Covering Indexes_ — <https://www.sqlite.org/queryplanner.html>
- **S5:** PostgreSQL Documentation, _`CREATE FUNCTION` (`LEAKPROOF` Optimization Barrier)_ — <https://www.postgresql.org/docs/current/sql-createfunction.html>
