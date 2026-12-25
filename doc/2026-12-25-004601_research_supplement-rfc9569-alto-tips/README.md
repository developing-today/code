# Research Supplement: IETF RFC 9569 - The ALTO Transport Information Publication Service (TIPS)

- **Batch / Track**: `21513-b655` / Track F (`F865-F867`)
- **Primary Source**: IETF RFC 9569, *The Application-Layer Traffic Optimization (ALTO) Transport Information Publication Service (TIPS)* (Proposed Standard, ALTO Working Group, K. Gao, R. Schott, Y. R. Yang, September 2024)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9569/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

Application-Layer Traffic Optimization (ALTO, RFC 7285) previously supported incremental updates via Server-Sent Events (ALTO/SSE, RFC 8895), which pushes updates over a single server-driven stream. RFC 9569 introduces the **Transport Information Publication Service (TIPS)**, an incremental RESTful extension to ALTO that lets clients explicitly and concurrently (in a non-blocking manner) pull specific snapshots or incremental updates over HTTP/2 or HTTP/3 while remaining compatible with HTTP/1.1.

## 2. Normative Specification Summary

### 2.1 The TIPS Updates Graph Model

- To publish incremental changes for a network information resource, an ALTO server constructs an **updates graph**: a directed acyclic graph (DAG) whose nodes are resource versions and whose edges are update items (snapshots or incremental patches).
- **Nodes (Versions)**:
  - Each node represents a specific version of the resource, identified by a sequence number (`JSONNumber`).
  - **Version `0`** is reserved as the initial empty/null state.
  - Each node carries a **`tag`** identifying its content, following the same format as the `tag` field in Section 10.3 of RFC 7285 and scoped strictly to that resource.
- **Edges (Update Items)**:
  - A directed edge from version `i` to version `j` represents an update item transitioning the resource state from version `i` to version `j`.
  - **Path Independence**: Different directed paths arriving at the same target version node MUST yield identical resource content.

### 2.2 Flexible Client Catch-Up and TIPS Views

- Given a client at base version `103` catching up to latest version `105`, the updates graph supports three equivalent strategies:
  1. Fetch a direct snapshot of version `105`.
  2. Apply sequential incremental updates (`103 -> 104`, then `104 -> 105`).
  3. Apply a server-provided **shortcut edge** (`103 -> 105`) if published in the graph.
- A **TIPS view** exposes URI patterns for fetching snapshots and incremental update items. A view may be created on demand when requested, shared across clients requesting the same network resource, or maintained perpetually by the server for frequently accessed resources.

## 3. Architectural Relevance to `developing-today/code`

1. **Pull-Based Concurrent Sync Over HTTP/2 & HTTP/3**: Replacing stateful SSE push streams with cacheable, version-addressed RESTful graph edges lets clients pipeline or parallelize delta fetches and leverage CDN/proxy caching.
2. **Path-Independent Version DAGs**: Enforcing path independence across snapshot edges, sequential deltas, and compacted shortcut edges gives sync engines a clean invariant for verifiable state catch-up.
3. **Zero-State Bootstrap via Version `0`**: Treating version `0` as the canonical empty/null state unifies full snapshots (`0 -> N`) and incremental diffs (`i -> j`) into a single graph abstraction.

## 4. Verification Checklist for Downstream Implementers

- Verify that applying sequential incremental edges (`i -> k -> j`) produces byte- or semantically-equivalent state to fetching the direct snapshot (`0 -> j`) or shortcut edge (`i -> j`).
- Confirm version `0` is strictly reserved as the empty/null initial state and never reused for non-empty content.
- Validate that resource `tag` values remain scoped per resource and change whenever node content changes.
