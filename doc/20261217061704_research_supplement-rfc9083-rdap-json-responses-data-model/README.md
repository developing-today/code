# RFC 9083: JSON Responses for the Registration Data Access Protocol (RDAP)

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track C (`C379`-`C381`), Batch `21513-b286`
- **Primary Source**: https://www.rfc-editor.org/info/rfc9083/

## 1. Scope & Five-Part Data Model

RFC 9083 (Standards Track, June 2021; obsoleting RFC 7483) specifies the JSON data structures used in **Registration Data Access Protocol (RDAP)** responses from Regional Internet Registries (RIRs) and Domain Name Registries (DNRs), carried under media type `application/rdap+json`.

The data model is organized into five layers:

1. Simple data types mapped to JSON primitives (strings, numbers, booleans, null).
2. Reusable JSON objects/arrays shared across responses (`rdapConformance`, `links`, `events`, `publicIds`, `notices`, `remarks`, `status`).
3. Object classes representing single-object lookups (domains, IP networks, autnums, entities, nameservers).
4. Search result wrappers containing arrays of matching object classes.
5. Structured error responses.

**Strict case sensitivity**: All JSON member names defined in RFC 9083 are **case-sensitive**; both servers and clients MUST transmit and process them using exact character case. Servers may omit unrequired/optional members according to local access or privacy policies.

## 2. Core Reusable Data Structures

| Member            | Required Fields                                                                    | Semantics                                                                                                                                                   |
| ----------------- | ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `rdapConformance` | Array of strings                                                                   | Lists specification/extension identifiers used to build the response (e.g., `["rdap_level_0", "lunarNIC_level_0"]`); may vary by client authorization level |
| `objectClassName` | String (REQUIRED on all object classes)                                            | Identifies the RDAP object type so clients can dispatch parsing unambiguously                                                                               |
| `links`           | `value`, `rel`, `href` (REQUIRED); `hreflang`, `title`, `media`, `type` (OPTIONAL) | Web Linking (`RFC 8288`) array; references to other RDAP entities use `rel: "related"` and `type: "application/rdap+json"`                                  |
| `events`          | `eventAction`, `eventDate` (REQUIRED); `eventActor`, `links` (OPTIONAL)            | Chronological lifecycle records (registration, expiration, last changed)                                                                                    |
| `publicIds`       | `type`, `identifier` (REQUIRED)                                                    | Maps external public identifiers to an RDAP object class                                                                                                    |

## 3. Caching & `self` Link Handling

- Clients **MUST** be able to process RDAP object instances even when no `self` link is present.
- When present, clients may use the `self` link as a cache key; servers **MAY** include more than one `self` link for a single object instance.

## 4. Operational & Spec-Gen Takeaways

- **Conformance-driven extension parsing**: RDAP validators should inspect `rdapConformance` first to determine which extension prefixes are active before rejecting unknown top-level members.
- **Required vs. policy-redacted fields**: Schema checks must enforce required structural keys (`objectClassName`, `links[].value/rel/href`, `events[].eventAction/eventDate`, `publicIds[].type/identifier`) while tolerating omitted optional registration fields and absent `self` links.
