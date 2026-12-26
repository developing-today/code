# RFC 9877: Registration Data Access Protocol (RDAP) Extension for Geofeed Data

- **RFC:** 9877
- **Title:** Registration Data Access Protocol (RDAP) Extension for Geofeed Data
- **Category:** Proposed Standard (IETF Stream, REGEXT Working Group / OPS Area)
- **Published:** October 2025
- **Authors:** J. Singh, T. Harrison
- **DOI:** `10.17487/RFC9877`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9877/>
- **Related Standards:** RFC 8805 (Self-Published IP Geolocation Feeds), RFC 9632 (Finding and Using Geofeed Data), STD 95 / RFC 7480 / RFC 7481 / RFC 9082 / RFC 9083 / RFC 9224 (RDAP), RFC 4180 (CSV), RFC 7111 (CSV Fragment Identifiers), RFC 6480 (RPKI)

## 1. Purpose and Scope (Section 1)

RFC 8805 and RFC 9632 define the self-published IP geolocation feed ("geofeed") CSV format and RPSL-based discovery. As Regional Internet Registries (RIRs) transition from RPSL (RFC 2622) to RDAP (STD 95), RFC 9877 brings geofeed discovery to RDAP IP network objects by specifying:

1. The `geofeed1` RDAP extension identifier.
2. The `geofeed` IANA link relation type.
3. The `application/geofeed+csv` IANA media type.
4. The `+csv` IANA structured syntax suffix.

Fetching, validating, and consuming the geofeed CSV payload itself remains governed by RFC 8805 and RFC 9632.

## 2. Protocol Specification (Section 2)

### 2.1 Media Type: `application/geofeed+csv` (Section 2.1, 6.3)

- Geofeed files are UTF-8 CSV files (RFC 3629) optionally ending with `#` comment lines carrying an RPKI signature (RFC 9632, RFC 6480).
- Because geofeed payloads are primarily consumed programmatically for IP address lookup rather than direct display, RFC 9877 registers `application/geofeed+csv` (rather than `text/csv`).
- No `charset` parameter is used because geofeed content is always UTF-8 (Section 2.1 of RFC 8805).

### 2.2 Geofeed Link Object in IP Network Responses (Section 2.2)

RDAP IP network objects (Section 5.4 of RFC 9083) include geofeed URLs in their `links` array (Section 4.2 of RFC 9083) with:

- `"value"`: Required RDAP link context URI.
- `"rel"`: `"geofeed"` (required).
- `"href"`: Target **HTTPS** URL of the geofeed file per Section 6 of RFC 9632 (required).
- `"type"`: `"application/geofeed+csv"` (**RECOMMENDED**).

**Multiplicity Rule:** An IP network object **MAY** contain zero or more geofeed link objects, typically zero or one. Multiple geofeed links **SHOULD NOT** be returned unless the server represents the data in multiple languages, in which case the server **SHOULD** include `"hreflang"` on each geofeed link object.

### 2.3 Extension Identifier: `geofeed1` (Section 2.3)

- A server using this extension **MUST** include `"geofeed1"` in `"rdapConformance"` (Section 4.1 of RFC 9083) on every lookup or search response containing an IP network object, as well as in the RDAP help response.
- When `"geofeed1"` is advertised in `"rdapConformance"`, the server **MUST** include a geofeed link object for every IP network object for which it holds a geofeed URL and is permitted to return it (not restricted by regulatory or similar constraints).
- Conversely, receiving an IP network object without a geofeed link from a `"geofeed1"` server lets a client infer that no geofeed URL is available for that object.
- Servers may also emit `"rel": "geofeed"` and `"type": "application/geofeed+csv"` without advertising `"geofeed1"`. Future versions will allocate new versioned extension identifiers.

## 3. Operational, Privacy, and Security Requirements (Sections 3-5)

- **Parent Object Walk (Section 3):** Because RDAP returns the most-specific IP network object (RFC 9082 Section 3.1.1), clients that find no geofeed link on the initial object should consider recursively querying parent objects.
- **Range Enforcement (Section 3):** Clients retrieving a geofeed file referenced by an IP network object **MUST** ignore any geofeed CSV entry whose IP address range falls outside that IP network object's address range.
- **Authoritative Discovery & Rate Limiting (Section 3):** Clients should use RDAP bootstrap (RFC 9224) to locate authoritative RDAP servers and **MUST NOT** perform frequent real-time geofeed lookups (RFC 9632 Section 6).
- **Privacy (Section 4):** Publishers **MUST** avoid exposing the location of any individual (RFC 9632 Section 7), and registry operators should verify compliance with local personal-data regulations (RFC 6973).
- **Security (Section 5):** Geofeed files **MUST** be referenced via `https://` URLs and may carry RPKI signatures (RFC 9632 Sections 5, 6, 9), alongside baseline RDAP security (RFC 7481, RFC 9560).

## 4. IANA Registrations (Section 6)

| IANA Registry              | Registered Value          | Key Details                                                                                                  |
| -------------------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------ |
| RDAP Extensions            | `geofeed1`                | Version 1 RDAP geofeed extension; Reference: RFC 9877                                                        |
| Link Relations             | `geofeed`                 | Refers to a resource with IP geofeed location information                                                    |
| Media Types                | `application/geofeed+csv` | Always UTF-8; no `charset` parameter; Intended usage: COMMON                                                 |
| Structured Syntax Suffixes | `+csv`                    | References RFC 4180, RFC 7111; fragment identifiers follow `text/csv` when defined, else media-type specific |
