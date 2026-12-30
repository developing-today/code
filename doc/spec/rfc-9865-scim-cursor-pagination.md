# RFC 9865: Cursor-Based Pagination of SCIM Resources

- **Status:** Proposed Standard (October 2025)
- **Authors:** M. Peterson (Ed., Independent), D. Zollner (Independent),
  A. Sehgal (Amazon Web Services)
- **Working Group / Area:** IETF SCIM WG, Security Area
- **Updates:** RFC 7643, RFC 7644
- **DOI:** `10.17487/RFC9865`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9865/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track E, E943-E945)

## 1. Purpose and Scope

RFC 9865 adds native cursor-based pagination to the System for Cross-domain
Identity Management (SCIM) protocol for both `GET` queries and `POST /.search`
requests. It removes the need for service providers backed by cursor-oriented
datastores to emulate RFC 7644 `startIndex` offset pagination, which is costly
or inconsistent on large, changing directories.

## 2. Query Parameters and Request Semantics (Section 2, Table 1)

| Parameter | Type            | Normative Requirements                                                                                                                                                                                                                         |
| --------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cursor`  | String (opaque) | URL-safe string using RFC 3986 Section 2.3 unreserved characters (`ALPHA / DIGIT / "-" / "." / "_" / "~"`). MUST be empty or omitted on the first request of a paginated sequence. Clients MUST treat the value as opaque.                     |
| `count`   | Integer         | Maximum number of query results to return per page. A negative value MUST be interpreted as `0`. A value of `0` returns no resources (only `totalResults` if supported). The server MUST NOT return more than `count` resources in a response. |

Both `cursor` and `count` may be passed as HTTP query parameters on `GET` or as
JSON body attributes in a `urn:ietf:params:scim:api:messages:2.0:SearchRequest`
payload sent to `/.search`.

## 3. Response Attributes (Section 2, Table 2)

A `urn:ietf:params:scim:api:messages:2.0:ListResponse` using cursor pagination
includes:

| Attribute        | Requirement        | Normative Semantics                                                                                                              |
| ---------------- | ------------------ | -------------------------------------------------------------------------------------------------------------------------------- |
| `nextCursor`     | Conditional        | MUST be included on every page except the final page. MUST be omitted ONLY on the final page (indicating traversal is complete). |
| `previousCursor` | Optional           | Enables backward traversal when supported by the provider. MUST NOT be included on the first page.                               |
| `totalResults`   | Optional (relaxed) | MAY be omitted when the service provider cannot efficiently calculate or estimate the total matching result count.               |

## 4. Pagination Error Handling (Section 2.1, Table 3)

RFC 9865 extends RFC 7644 Table 9 (`scimType` detail error keywords) with three
HTTP `400 Bad Request` error types:

| `scimType`      | HTTP Status | Trigger Condition                                                                                             |
| --------------- | ----------- | ------------------------------------------------------------------------------------------------------------- |
| `invalidCursor` | `400`       | The supplied `cursor` value is syntactically malformed, unrecognized, or incompatible with the query/session. |
| `expiredCursor` | `400`       | The supplied `cursor` was valid previously but has timed out or been invalidated.                             |
| `invalidCount`  | `400`       | The supplied `count` value is invalid (for example, non-integer or violates provider bounds where rejected).  |

## 5. Pagination Modes and Dual-Mode Interoperability (Sections 2.3-2.4)

Service providers may support:

1. **Cursor-only pagination:** Advertises `cursor: true, index: false`.
2. **Index-only pagination (legacy RFC 7644):** Advertises `cursor: false, index: true`.
3. **Dual-mode pagination:** Supports both `cursor` and `startIndex`. When
   adding cursor pagination to an existing index-only server, setting
   `defaultPaginationMethod` to `"index"` is recommended to preserve backward
   compatibility for existing clients that omit both `cursor` and `startIndex`.

## 6. ServiceProviderConfig Discovery Extension (Section 4)

RFC 9865 adds an optional complex `pagination` attribute to the
`urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig` resource:

| Sub-Attribute             | Type             | Requirement | Description                                                                              |
| ------------------------- | ---------------- | ----------- | ---------------------------------------------------------------------------------------- |
| `cursor`                  | Boolean          | REQUIRED    | `true` if cursor-based pagination is supported.                                          |
| `index`                   | Boolean          | REQUIRED    | `true` if `startIndex` index-based pagination is supported.                              |
| `defaultPaginationMethod` | String           | OPTIONAL    | `"cursor"` or `"index"`, indicating which method is used when neither parameter is sent. |
| `defaultPageSize`         | Positive Integer | OPTIONAL    | Default number of results returned when `count` is omitted.                              |
| `maxPageSize`             | Positive Integer | OPTIONAL    | Maximum number of results the server will return per page.                               |
| `cursorTimeout`           | Positive Integer | OPTIONAL    | Cursor lifetime in seconds before expiration.                                            |

## 7. Security Considerations (Section 5)

1. **Per-page authorization:** Service providers MUST enforce authorization
   checks continuously on every paginated request, not only on the initial
   query.
2. **Permission revocation:** Active cursors MUST be invalidated (or re-filtered
   strictly) when the caller's permissions change.
3. **Uniform error responses:** Avoid oracle leaks by returning uniform errors
   that do not reveal whether unauthorized resources exist behind a cursor.
4. **DoS and abuse protection:** Enforce rate limiting (RFC 6585 `429 Too Many
Requests`) and RFC 7644 `tooMany` error responses to protect against cursor
   flooding and unbounded state exhaustion.

## 8. IANA Considerations (Section 6)

IANA updates the SCIM Schema URIs registry entries for `ListResponse`,
`SearchRequest`, and `ServiceProviderConfig` to add RFC 9865 as a reference.

## 9. Implementation Checklist

- [ ] Accept `cursor` (RFC 3986 Section 2.3 unreserved chars) and `count` on
      `GET` and `POST /.search`.
- [ ] Clamp negative `count` to `0`, return zero resources on `count=0`, and
      never return more than `count` items.
- [ ] Emit `nextCursor` on all non-final pages, omit `nextCursor` only on the
      final page, and never emit `previousCursor` on the first page.
- [ ] Return HTTP `400` with `scimType` set to `invalidCursor`, `expiredCursor`,
      or `invalidCount` as appropriate.
- [ ] Expose `pagination` metadata in `/ServiceProviderConfig`.
- [ ] Enforce per-page authorization, cursor invalidation on privilege change,
      and rate limiting.
