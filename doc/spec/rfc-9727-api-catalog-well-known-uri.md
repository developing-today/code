# RFC 9727: api-catalog: A Well-Known URI and Link Relation to Help Discovery of APIs

## Metadata

- **Specification**: IETF RFC 9727 (Proposed Standard, Internet Standards Track)
- **Publication Date**: June 2025
- **Author**: K. Smith (Vodafone)
- **Working Group / Area**: Building Blocks for HTTP APIs (HTTPAPI) / Web and Internet Transport (WIT)
- **Publication Stream**: IETF
- **DOI**: `10.17487/RFC9727`
- **Canonical Reference**: https://www.rfc-editor.org/info/rfc9727/
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9727 defines the `api-catalog` well-known URI (`/.well-known/api-catalog`) and the `api-catalog` link relation type to enable automated discovery and consumption of a Publisher's published Application Programming Interfaces (APIs).

- **Primary Goal**: Allow external (or authorized internal) machine clients to discover a Publisher's public API endpoints and associated metadata (purpose, usage policies, version details, OpenAPI specifications, status endpoints, and human-readable documentation) via a standardized discovery entry point.
- **Non-Goals**: RFC 9727 does not mandate specific URI path hierarchies for API endpoints (APIs need not live under `/.well-known/api-catalog/` or on the same host), nor does it govern domain name registration or replace existing API management portals.
- **Key Terms**: A _Publisher_ is an organization, company, or individual publishing one or more APIs. Requirement keywords (`MUST`, `SHALL`, `SHOULD`, `RECOMMENDED`, `MAY`) follow BCP 14 (RFC 2119, RFC 8174). HTTPS/TLS is recommended throughout.

## 2. The `api-catalog` Well-Known URI

Per RFC 8615 (Section 3), the path suffix `api-catalog` is appended to `/.well-known/`:

- The well-known URI MUST be named `api-catalog` (`/.well-known/api-catalog`) and is intended for HTTPS servers publishing APIs.
- The Publisher chooses the physical URI of the API catalog document; `/.well-known/api-catalog` resolves to it (directly or via HTTP redirection).
- **GET Requirement**: A supporting Publisher SHALL resolve an HTTPS `GET` request to `/.well-known/api-catalog` and return an API catalog document.
- **HEAD Requirement**: A supporting Publisher SHALL resolve an HTTPS `HEAD` request to `/.well-known/api-catalog` with a response containing a `Link` header carrying the `api-catalog` relation(s).

## 3. Link Relation Types

### 3.1 `api-catalog` Link Relation

RFC 9727 registers the `api-catalog` link relation (RFC 8288), identifying a target resource that lists APIs available from the Publisher of the link context. Publishers may advertise it in HTTP `Link` headers (e.g., `Link: </my_api_catalog.json>; rel=api-catalog`) and/or HTML payloads (`<a href="my_api_catalog.json" rel="api-catalog">`).

### 3.2 Additional Link Relations in Catalogs

- **`item` (RFC 6573)**: Identifies a target resource that is a member API of the catalog (used in bookmark-style Linksets).
- **Web Service Link Relations (RFC 8631, Appendix A.1)**:
  - `service-desc`: Machine-readable API description (e.g., OpenAPI Specification v3.1.0 YAML/JSON, N3).
  - `service-doc`: Human-readable API documentation (HTML, plain text).
  - `service-meta`: Machine-readable additional metadata (e.g., usage policies).
  - `status`: Machine- and/or human-readable API health/status endpoint.

## 4. API Catalog Document Format and Structure

### 4.1 Required Contents

- The API catalog MUST include hyperlinks to API endpoints.
- It is RECOMMENDED to include metadata such as usage policies, API version information, and links to OpenAPI definitions. If omitted from the catalog itself, the Publisher SHOULD expose that metadata at the listed API endpoint URIs.

### 4.2 Mandatory Linkset Format and Content Negotiation

- **Mandatory Media Type**: Publishers MUST publish the API catalog in the Linkset JSON format `application/linkset+json` (RFC 9264, Section 4.2).
- **Profile Parameter**: The Linkset SHOULD include the `profile` media-type parameter (RFC 9264 Section 5, RFC 7284) set to `"https://www.rfc-editor.org/info/rfc9727"`, e.g.:
  `Content-Type: application/linkset+json; profile="https://www.rfc-editor.org/info/rfc9727"`
- **Alternative Formats**: Publishers MAY offer additional formats (such as `APIs.json`, `RESTdesc`, `HAL`, or `Schema.org WebAPI`) via HTTP content negotiation (RFC 9110 Section 12) at `/.well-known/api-catalog`, but MUST still implement at least a minimal `application/linkset+json` representation containing API endpoint hyperlinks.

### 4.3 Representative Linkset Patterns

1. **Full Metadata Pattern (Appendix A.1)**: Each object in the `linkset` array uses the API URI as `anchor` and attaches `service-desc`, `service-doc`, `service-meta`, and `status` link arrays.
2. **Bookmark Pattern (Appendix A.2)**: A single `linkset` entry sets `anchor` to `https://www.example.com/.well-known/api-catalog` and enumerates APIs under `item: [{"href": "..."}, ...]`.
3. **Nested Catalogs Pattern (Section 4.3, Appendix A.4)**: An API catalog MAY reference sub-catalogs (grouped by business domain, technology category, or subdomain) using the `api-catalog` link relation inside the `linkset` array.

## 5. Operational Considerations

- **Multi-Domain APIs (Section 5.1)**: Publishers hosting APIs across multiple domains SHOULD publish `/.well-known/api-catalog` on each domain, choose one canonical instance, and redirect secondary domains to the canonical URI. For APIs hosted on third-party domains where the Publisher is not the domain authority, the Publisher's catalog MAY link to the third party's `/.well-known/api-catalog` via the `api-catalog` relation.
- **Private/Internal APIs (Section 5.2)**: `/.well-known/api-catalog` may be deployed on internal networks for authorized users, subject to stricter access controls.
- **Scalability (Section 5.3)**: Large portfolios should split into nested sub-catalogs and SHOULD use HTTP caching and compression to limit network and client parsing overhead.
- **Monitoring and Lifecycle Maintenance (Section 5.4)**: Publishers are RECOMMENDED to monitor availability and latency, correlate discovery traffic with API usage, prune stale entries during releases (optionally annotating legacy/deprecated versions), and run automated JSON syntax validation, linting, and human proofreading.
- **API Management Integration (Section 5.5)**: Existing API management platforms can emit or refresh `/.well-known/api-catalog` automatically as a pre-release or post-release pipeline step.

## 6. IANA Considerations

| Registry                       | Identifier                                | Key Fields                                                                                                      | Reference            |
| ------------------------------ | ----------------------------------------- | --------------------------------------------------------------------------------------------------------------- | -------------------- |
| Well-Known URIs (RFC 8615)     | `api-catalog`                             | Status: `permanent`; Change Controller: `IETF`                                                                  | RFC 9727 Section 7.1 |
| Link Relation Types (RFC 8288) | `api-catalog`                             | Description: Refers to a list of APIs available from the Publisher of the link context                          | RFC 9727 Section 7.2 |
| Profile URIs (RFC 7284)        | `https://www.rfc-editor.org/info/rfc9727` | Common Name: `API catalog`; Description: Profile URI to request or signal a Linkset representing an API catalog | RFC 9727 Section 7.3 |

## 7. Security Considerations

- **Transport Security**: TLS SHOULD be used exclusively (`https://`) to prevent tampering with catalog responses; RFC 8615 Section 4 security considerations apply.
- **Privacy and Metadata Review**: Publishers SHOULD audit catalogs prior to publication to prevent leakage of personal, business, or sensitive internal metadata (e.g., internal hostnames must not appear in public catalogs).
- **Access Control and Least Privilege**: External requests and monitoring roles SHOULD have read-only access to `/.well-known/api-catalog`; write privileges SHOULD be restricted to release/update roles. Internal catalogs SHOULD enforce CORS policies and ACLs.
- **Abuse Mitigation and Hygiene**: Rate limiting is RECOMMENDED to mitigate DoS/scraping abuse. Regular catalog audits also help identify and decommission unmaintained "zombie" APIs.

## 8. Conformance Checklist

- [ ] Serve `/.well-known/api-catalog` exclusively over HTTPS.
- [ ] Return `application/linkset+json; profile="https://www.rfc-editor.org/info/rfc9727"` on `GET`.
- [ ] Return an appropriate `Link` header with `rel="api-catalog"` on `HEAD`.
- [ ] Ensure every listed API has valid endpoint hyperlinks and either inline or target-hosted metadata.
- [ ] Configure canonical redirects for multi-domain portfolios and audit against internal-only or zombie API leaks.
