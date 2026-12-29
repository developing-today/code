# Research Supplement: RFC 9425 JSON Meta Application Protocol (JMAP) for Quotas

- **Batch**: `21513-b390` (Track C, cells `C517-C519`)
- **Primary Source**: R. Cordier, "JSON Meta Application Protocol (JMAP) for Quotas," RFC 9425, June 2023 (<https://www.rfc-editor.org/info/rfc9425/>)

## 1. Capability and Read-Only Model

RFC 9425 defines the `urn:ietf:params:jmap:quota` capability for inspecting storage and object-count quotas over JMAP (RFC 8620). Quotas are modeled as a read-only data type (`Quota`) managed server-side and queried by clients via standard JMAP synchronization methods rather than client-mutated `/set` operations.

## 2. Core Data Model and Methods

- **Key `Quota` Properties**:
  - `resourceType`: Unit of measurement (such as `octets` or `count`).
  - `used`: Current consumption as an unsigned integer.
  - `hardLimit`: Mandatory upper bound (`UnsignedInt`) beyond which the server rejects new allocations.
  - `softLimit` (`UnsignedInt|null`) and `warnLimit` (`UnsignedInt|null`): Optional lower thresholds for soft enforcement and proactive client warnings.
  - `scope`: Domain over which the quota applies (e.g., `account`, `domain`, `global`).
- **Methods**:
  - **`Quota/get`**: Retrieves `Quota` objects by ID (or all quotas for an `accountId`), supporting result-reference chaining (`#ids` from `Quota/changes`).
  - **`Quota/changes`**: Returns state-token deltas (`created`, `updated`, `destroyed`) so clients can incrementally refresh quota gauges without full re-fetches.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9425 URL resolves.
