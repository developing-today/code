# RFC 9911: Common YANG Data Types

- **Status:** Proposed Standard (December 2025)
- **Category:** Standards Track (IETF NETMOD Working Group, Operations and Management Area)
- **Author:** J. Schoenwaelder (Ed.)
- **DOI:** `10.17487/RFC9911`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9911/
- **Obsoletes:** RFC 6991 (and supersedes RFC 6021)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9911 publishes updated revisions (`2025-12-22`) of the two foundational IETF YANG type libraries: `ietf-yang-types` and `ietf-inet-types`. It obsoletes RFC 6991, incorporates verified errata (including RFC 6991 Errata 4076 and 5105), aligns identifier rules with YANG 1.1 (RFC 7950), aligns time/date semantics with RFC 9557, and adds 24 new general-purpose and Internet networking data types.

## 2. Cross-Module Behavioral Updates

- **YANG 1.1 `yang-identifier` Alignment:** Drops the YANG 1.0 restriction forbidding identifiers beginning with `xml` (case-insensitive), matching RFC 7950.
- **Leap Seconds and Timezone Semantics (RFC 9557):** Time-bearing types support leap seconds (`60`) and adopt RFC 9557 offset semantics distinguishing `Z` (UTC with unknown local offset) from `+00:00` (UTC as local offset) and `-00:00` (local offset unknown).
- **Updated References:** Updates `uuid` to reference RFC 9562; updates IANA `YANG Module Names` registry entries for `ietf-yang-types` and `ietf-inet-types` from RFC 6991 to RFC 9911 (Section 5).

## 3. `ietf-yang-types` (`prefix yang`, Revision `2025-12-22`)

Namespace: `urn:ietf:params:xml:ns:yang:ietf-yang-types`

### 3.1 14 New Types Added in RFC 9911

| Category             | New Typedefs                                                                                                                                  | Notes                                                                   |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| Calendar Date        | `date`, `date-no-zone`                                                                                                                        | ISO 8601 / RFC 3339 date with optional or omitted timezone              |
| Time of Day          | `time`, `time-no-zone`                                                                                                                        | Time of day with leap-second (`60`) support                             |
| Duration (32/64-bit) | `hours32`, `minutes32`, `seconds32`, `centiseconds32`, `milliseconds32`, `microseconds32`, `microseconds64`, `nanoseconds32`, `nanoseconds64` | Unsigned integer durations (`centiseconds32` maps SMIv2 `TimeInterval`) |
| Localization         | `language-tag`                                                                                                                                | BCP 47 / RFC 5646 language tag (maps SMIv2 `LangTag`)                   |

### 3.2 18 Retained Types

`counter32`, `zero-based-counter32`, `counter64`, `zero-based-counter64`, `gauge32`, `gauge64`, `object-identifier`, `object-identifier-128`, `date-and-time`, `timeticks`, `timestamp`, `phys-address`, `mac-address`, `xpath1.0`, `hex-string`, `uuid`, `dotted-quad`, and `yang-identifier`.

## 4. `ietf-inet-types` (`prefix inet`, Revision `2025-12-22`)

Namespace: `urn:ietf:params:xml:ns:yang:ietf-inet-types`

### 4.1 10 New Types Added in RFC 9911

| Category             | New Typedefs                                                                  | Notes                                                                                                  |
| -------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| IP Protocols         | `protocol-number`, `upper-layer-protocol-number`                              | `uint8` IPv4 protocol / IPv6 next-header values                                                        |
| Link-Local Addresses | `ip-address-link-local`, `ipv4-address-link-local`, `ipv6-address-link-local` | Union plus IPv4 `169.254.0.0/16` (RFC 3927) and IPv6 `fe80::/10` (RFC 4291)                            |
| Address + Prefix     | `ip-address-and-prefix`, `ipv4-address-and-prefix`, `ipv6-address-and-prefix` | Interface address combined with prefix length (`<addr>/<len>`)                                         |
| Host & Email         | `host-name`, `email-address`                                                  | `host-name` (`length "2..max"`, RFC 952/1123); internationalized `email-address` (RFC 5322 / RFC 6532) |

### 4.2 Updated Union and 17 Retained Types

- **`inet:host` Update:** Redefined as `union { type ip-address; type host-name; }` (replacing `domain-name` with `host-name`).
- **Retained Types:** `ip-version`, `dscp`, `ipv6-flow-label`, `port-number`, `as-number`, `ip-address`, `ipv4-address`, `ipv6-address`, `ip-address-no-zone`, `ipv4-address-no-zone`, `ipv6-address-no-zone`, `ip-prefix`, `ipv4-prefix`, `ipv6-prefix`, `domain-name`, `host`, and `uri`.

## 5. Implementation Checklist for `developing-today/code`

1. Pin or support revision `2025-12-22` of `ietf-yang-types` and `ietf-inet-types` in YANG schema parsers and code generators.
2. Validate leap-second (`60`) and RFC 9557 timezone offset semantics (`Z` vs `+00:00`) across `date-and-time`, `date`, and `time`.
3. Update `inet:host` validation to accept `ip-address | host-name` (`length "2..max"`) and add support for `ip-address-and-prefix`, link-local address types, and `email-address`.
4. Ensure `yang-identifier` allows `xml`-prefixed names per YANG 1.1 (RFC 7950).
