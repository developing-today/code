# Research Supplement: RFC 7808 Time Zone Data Distribution Service (TZDIST) (C493-C495)

- **Batch**: `21513-b372` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Douglass & C. Daboo, _Time Zone Data Distribution Service_, RFC 7808 (Proposed Standard, March 2016), https://www.rfc-editor.org/info/rfc7808/

## 1. Protocol Model and Distribution Hierarchy

RFC 7808 defines TZDIST, an HTTP-based JSON API for distributing time zone rules and metadata to calendaring, scheduling, and OS clients without requiring full OS/package updates whenever governments change DST rules. It is data-source agnostic (commonly backed by the IANA Time Zone Database, RFC 6557).

- **Root Providers**: Authoritative TZDIST servers that source time zone data from one or more publishers.
- **Secondary Providers**: Caching servers positioned closer to clients to absorb read volume and reduce load on root providers.

## 2. Core Data Concepts and Query Semantics

| Concept                | Definition in RFC 7808                                                                                                                                                      |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Observance**         | A contiguous period of time during which a time zone maintains a constant UTC offset.                                                                                       |
| **Time Zone Metadata** | Auxiliary properties outside raw rule transitions: publisher name, version identifier, aliases, and localized names.                                                        |
| **Time Zone Aliases**  | Mappings from legacy/alternate names to canonical identifiers (e.g., `US/Eastern` -> `America/New_York`), accepted interchangeably in `tzid` URI template variables.        |
| **Localized Names**    | Locale-specific display names negotiated via the HTTP `Accept-Language` header; matched alongside identifiers and aliases when searching via the `pattern` query parameter. |

## 3. Service Discovery and Synchronization

- **DNS SRV Discovery**: Clients MUST honor `TTL`, `Priority`, and `Weight` per RFC 2782:
  - Plain HTTP: `_timezone._tcp` (e.g., port `80`).
  - HTTPS (TLS): `_timezones._tcp` (e.g., port `443`).
- **Conditional Caching & Sync**: On `get` actions, servers emit HTTP `ETag` and `Cache-Control` headers. Clients persist the `ETag` alongside the request-URI and issue HTTP conditional requests (`If-None-Match`) to pull only changed time zone definitions, and cache redirect targets subject to `Cache-Control`.

## 4. Engineering Takeaways

1. **Decouple rule updates from application releases**: serving IANA TZDB updates over standard HTTP + `ETag` allows edge/CDN secondary caches to fan out emergency DST rule changes within minutes.
2. **Treat aliases as first-class lookup keys while storing canonical IDs**: accepting aliases in `tzid` queries preserves backward compatibility with legacy calendar data.
3. **Honor `Accept-Language` and `Cache-Control` together**: localized metadata responses must vary caching cleanly so clients in different locales do not receive mismatched zone labels.

- **Primary Source**: M. Douglass & C. Daboo, _Time Zone Data Distribution Service_, RFC 7808 (Proposed Standard, March 2016), https://www.rfc-editor.org/info/rfc7808/
  | Concept | Definition in RFC 7808 |
  | --- | --- |
  | **Observance** | A contiguous period of time during which a time zone maintains a constant UTC offset. |
  | **Time Zone Metadata** | Auxiliary properties outside raw rule transitions: publisher name, version identifier, aliases, and localized names. |
  | **Time Zone Aliases** | Mappings from legacy/alternate names to canonical identifiers (e.g., `US/Eastern` -> `America/New_York`), accepted interchangeably in `tzid` URI template variables. |
  | **Localized Names** | Locale-specific display names negotiated via the HTTP `Accept-Language` header; matched alongside identifiers and aliases when searching via the `pattern` query parameter. |
