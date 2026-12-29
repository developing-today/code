# RFC 9875: HTTP Cache Groups

- **RFC:** 9875
- **Title:** HTTP Cache Groups
- **Category:** Proposed Standard (IETF Stream, HTTP Working Group / WIT Area)
- **Published:** October 2025
- **Author:** M. Nottingham
- **DOI:** `10.17487/RFC9875`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9875/>
- **Related Standards:** RFC 9110 (HTTP Semantics, STD 97), RFC 9111 (HTTP Caching, STD 98), RFC 9651 (Structured Field Values for HTTP), RFC 9213 (Targeted HTTP Cache Control)

## 1. Purpose and Scope (Section 1)

Standard HTTP caching (RFC 9111) tracks freshness per individual resource. RFC 9875 defines a standardized mechanism for grouping stored HTTP responses using opaque string labels so caches can:

1. Invalidate sets of related stored responses following state-changing requests or administrative actions without relying on URL-prefix heuristics.
2. Inform cache optimization and eviction policies using server-expressed response relationships.

**Scope Boundaries:**

- Operates strictly within a **single cache** and across stored responses belonging to a **single origin server**.
- Does **not** synchronize state across cache hierarchies or meshes.
- Does **not** associate stored responses across different origins.

## 2. `Cache-Groups` Response Header Field (Section 2)

- **Syntax:** Structured Field `List` of `String` members (Sections 3.1 and 3.3.3 of RFC 9651).
- **Semantics:** Each opaque String identifies a cache group to which the stored response belongs. Caches attach no structural meaning to the string content beyond exact identity.
- **Ordering and Parameters:** Member order is not significant. Unrecognized Structured Field Parameters **MUST** be ignored.
- **Minimum Capacity Requirement:** Implementations **MUST** support at least **32 groups** in a single header field value, with at least **32 characters** per member string (subject to generic HTTP field length limits).

Example:

```http
HTTP/1.1 200 OK
Content-Type: application/javascript
Cache-Control: max-age=3600
Cache-Groups: "scripts"
```

### 2.1 Group Matching Rules (Section 2.1)

Two stored responses in the same cache belong to the same group if and only if **both** conditions hold:

1. Both responses include a `Cache-Groups` response header containing the exact same `String` (at any position in the List), compared **character-by-character (case-sensitive)**.
2. Both responses share the **same URI origin** (Section 4.3.1 of RFC 9110).

### 2.2 Invalidation Semantics (Section 2.2.1)

- When a cache invalidates a stored response, it **MAY** invalidate any other stored responses sharing one or more groups with that response (per Section 2.1).
- **Non-Cascading Rule:** Grouped invalidations **do not cascade** (invalidating response B because it shares a group with response A does not trigger invalidation of response C via another group held only by B).
- Cache extensions such as Targeted HTTP Cache Control (RFC 9213) may strengthen `MAY` into a mandatory invalidation requirement for caches processing that extension.

## 3. `Cache-Group-Invalidation` Response Header Field (Section 3)

- **Syntax:** Structured Field `List` of `String` members (RFC 9651 Sections 3.1 and 3.3.3).
- **Semantics:** Lists cache groups that should be invalidated as a side effect of a state-changing response.
- **Safe Method Prohibition:** `Cache-Group-Invalidation` **MUST** be ignored on responses to requests with a **safe method** (such as `GET`, per Section 9.2.1 of RFC 9110).
- **Unsafe Method Handling:** On responses to unsafe requests (such as `POST`, `PUT`, `DELETE`, `PATCH`), a cache **MAY** invalidate any stored responses matching any listed group within the same origin (per Section 2.1).
- **Ordering, Parameters, and Limits:** Member order is insignificant; unrecognized parameters are ignored; implementations **MUST** support at least **32 groups** per field value and at least **32 characters** per group string.

Example:

```http
HTTP/1.1 200 OK
Content-Type: text/html
Cache-Group-Invalidation: "eurovision-results", "australia"
```

## 4. IANA Registrations (Section 4)

Registered in the **Hypertext Transfer Protocol (HTTP) Field Name Registry**:

| Field Name                 | Status    | Reference |
| -------------------------- | --------- | --------- |
| `Cache-Groups`             | permanent | RFC 9875  |
| `Cache-Group-Invalidation` | permanent | RFC 9875  |

## 5. Security Considerations (Section 5)

- Because grouping and invalidation are scoped by URI origin, **shared-hosting origins** hosting multiple mutually untrusted parties allow one party to attach its responses to another party's cache groups or emit `Cache-Group-Invalidation` signals affecting another party's cached entries.
- Shared-hosting platforms mitigating cross-tenant cache interference should restrict or sanitize emission of `Cache-Groups` and `Cache-Group-Invalidation` per tenant or path prefix.

## 6. Implementation Conformance Checklist

- [ ] Parse `Cache-Groups` and `Cache-Group-Invalidation` as RFC 9651 Structured Field Lists of Strings, ignoring unrecognized parameters and list order.
- [ ] Enforce minimum support for 32 group strings per header and 32 characters per string.
- [ ] Scope group membership and invalidation strictly to exact case-sensitive string equality within the same URI origin.
- [ ] Ignore `Cache-Group-Invalidation` on all responses to safe HTTP methods (RFC 9110 Section 9.2.1).
- [ ] Prevent cascading invalidations across transitive group memberships.
