# RFC 9910: RDAP Regional Internet Registry (RIR) Search

- **Status:** Proposed Standard (January 2026)
- **Category:** Standards Track (IETF REGEXT Working Group, Operations and Management Area)
- **Authors:** T. Harrison, J. Singh
- **DOI:** `10.17487/RFC9910`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9910/
- **Extends:** RFC 7480, RFC 9082, RFC 9083, RFC 9536
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9910 extends the Registration Data Access Protocol (RDAP) so Regional Internet Registries (RIRs) can provide WHOIS-parity search capabilities over Internet Number Resources (IP network allocations/assignments and Autonomous System Numbers). Core RDAP (RFC 9082) defined search endpoints for domains, nameservers, and entities, but omitted IP network (`ips`) and ASN (`autnums`) search as well as hierarchical tree navigation and reverse entity lookups.

## 2. Basic Number-Resource Searches (Section 2)

Servers implementing RFC 9910 expose search path segments for IP networks and ASNs using query parameters with trailing `*` wildcard matching per RFC 9082 Section 4.1:

- `ips?handle=<pattern>` -- search IP network objects by registry handle
- `ips?name=<pattern>` -- search IP network objects by network name
- `autnums?handle=<pattern>` -- search ASN objects by registry handle
- `autnums?name=<pattern>` -- search ASN objects by ASN name

Responses wrap matching objects in top-level JSON arrays named `ipSearchResults` or `autnumSearchResults`.

## 3. Hierarchical Relation Searches (Section 3)

RFC 9910 defines hierarchical lookup paths of the form:

`<resource>/rirSearch1/<relation>/<object>[?status=<status>]`

where `<resource>` is `ips`, `autnums`, or reverse `domains`, and `<relation>` is one of four tree relations:

| Relation      | Cardinality | Semantics                                                                  | Response Shape                                                                  |
| ------------- | ----------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| `rdap-up`     | Single      | Immediate parent covering `<object>`                                       | Direct RDAP object, or HTTP `404`                                               |
| `rdap-top`    | Single      | Least-specific covering object in registry                                 | Direct RDAP object, or HTTP `404`                                               |
| `rdap-down`   | Multiple    | Immediate child allocations/assignments                                    | `ipSearchResults` / `autnumSearchResults` (HTTP `404` with empty array if none) |
| `rdap-bottom` | Multiple    | Most-specific covering objects (may include less-specific residual object) | `ipSearchResults` / `autnumSearchResults` (HTTP `404` with empty array if none) |

### 3.1 Status Filtering and Link Relations

- **Optional `?status=<status>` filter:** Allows clients to filter relation results by RDAP status value (for example, `?status=active` to skip an IANA-to-RIR delegation block). If a server does not support status filtering for a query, it MUST respond with HTTP `501 Not Implemented`.
- **Link Relations:** Servers MAY include `links` entries with `rel` values `rdap-up`, `rdap-down`, `rdap-top`, `rdap-bottom`, and `rdap-active`. Note that `rdap-active` is a link-relation qualifier only (never a path segment) and is paired with a traversal relation such as `"rel": "rdap-up rdap-active"`.

## 4. Reverse Search Extension (Section 5)

RFC 9910 builds on RFC 9536 (RDAP Reverse Search) by registering `ips` and `autnums` as searchable resource types indexed by related `entity` properties:

- `fn` (formatted name in jCard)
- `handle` (entity handle)
- `email` (email address in jCard)
- `role` (entity role, e.g., `registrant`, `technical`, `abuse`)

Corresponding JSONPath mappings are registered in the IANA RDAP Reverse Search Mapping registry (Section 10.4).

## 5. Conformance Identifiers and IANA Registrations (Sections 6 & 10)

Servers supporting RFC 9910 MUST advertise all five extension identifiers in the `/help` response `rdapConformance` array:

- `rirSearch1`
- `ips`
- `autnums`
- `ipSearchResults`
- `autnumSearchResults`

IANA registrations also add link relations `rdap-up`, `rdap-down`, `rdap-top`, `rdap-bottom`, and `rdap-active`, plus the reverse search properties and JSONPath mappings for `ips` and `autnums`.

## 6. Implementation Checklist for `developing-today/code`

1. Verify `/help` `rdapConformance` checks for all five tokens (`rirSearch1`, `ips`, `autnums`, `ipSearchResults`, `autnumSearchResults`) before issuing RIR search queries.
2. Support basic `ips`/`autnums` searches (`handle`, `name`) and relation searches (`rdap-up`, `rdap-top`, `rdap-down`, `rdap-bottom`) with proper handling of HTTP `404` (empty results) and HTTP `501` (unsupported `?status=`).
3. Parse multi-token link `rel` values containing `rdap-active` alongside traversal relations.
4. Support RFC 9536 reverse search queries targeting `ips` and `autnums` via `entity` properties `fn`, `handle`, `email`, and `role`.
