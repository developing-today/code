# RFC 10037: Registration Data Access Protocol (RDAP) Extension for DNS Time-to-Live (TTL) Values

## Metadata

- **RFC:** [RFC 10037](https://www.rfc-editor.org/info/rfc10037/)
- **Title:** Registration Data Access Protocol (RDAP) Extension for DNS Time-to-Live (TTL) Values
- **Status:** Proposed Standard (IETF Standards Track, REGEXT WG / OPS Area)
- **Published:** August 2026
- **DOI:** `10.17487/RFC10037`
- **Author:** G. Brown (ICANN)
- **Normative References:** STD 95 (RFC 7480, RFC 7481, RFC 9082, RFC 9083, RFC 9224), RFC 2181 (DNS Clarifications), RFC 9499 (DNS Terminology), IANA RDAP Extensions Registry, IANA DNS Resource Record (RR) TYPEs Registry
- **Related Specifications:** RFC 5730 (EPP), RFC 9803 (EPP Mapping for DNS TTL Values)

## 1. Scope and Motivation (Section 1)

RDAP (STD 95 / RFC 9083) exposes delegation and glue records (`NS`, `DS`, `A`, `AAAA`) for domain and nameserver objects, but lacked a mechanism to report the provisioned DNS Time-to-Live (TTL) values of those RRsets. RFC 10037 defines the `ttl0` RDAP extension so registry operators can include provisioned RRset TTLs in RDAP domain and nameserver responses to support out-of-band DNS debugging.

## 2. RDAP Response Format (`ttl0_data`, Section 3)

- **Conformance Identifier (Section 3.2):** Servers returning TTL values MUST include `"ttl0"` in the response's `"rdapConformance"` array.
- **Placement:** Servers MAY include a `"ttl0_data"` member on any **domain** object (RFC 9083 Section 5.3) or **nameserver** object (RFC 9083 Section 5.2). Clients that do not implement RFC 10037 SHOULD ignore `"ttl0_data"`.
- **Object Structure:**
  - `"values"` (required): JSON object mapping uppercase IANA-registered DNS RR type mnemonics (e.g., `"NS"`, `"DS"`, `"A"`, `"AAAA"`) to their provisioned TTL values.
  - `"remarks"` (optional): Array of standard RDAP remark objects (RFC 9083 Section 4.3) explaining registry TTL policies or constraints.
- **Value Encoding and Semantics (Sections 3, 3.1):**
  - Record type keys MUST be **all uppercase** and MUST be registered in the IANA DNS `Resource Record (RR) TYPEs` registry.
  - TTL values MUST be unsigned integers in the range `0` to `2147483647` (`2^31 - 1`, per RFC 2181 Section 8), encoded as JSON numbers with **no fractional component and no exponent notation**.
  - Values MUST reflect the **provisioned TTL in the registry database**, NOT the live decaying remaining TTL observed from recursive or authoritative DNS queries.
  - Per RFC 2181 Section 5.2, TTLs apply to RRsets rather than individual resource records.

### Example Domain Object

```json
{
  "objectClassName": "domain",
  "rdapConformance": ["rdap_level_0", "ttl0"],
  "ldhName": "domain.example",
  "ttl0_data": {
    "values": {
      "NS": 3600,
      "DS": 300
    },
    "remarks": [
      {
        "description": [
          "For more information about the .example registry policy relating to DS record TTL changes, see https://domain.example"
        ],
        "links": [
          {
            "rel": "related",
            "title": ".Example Registry DNS TTL Policy",
            "href": "https://domain.example"
          }
        ]
      }
    ]
  }
}
```

## 3. Operational, IANA, and Security Considerations (Sections 4 - 6)

- **Server Decoupling (Section 4.1):** Complementary to EPP DNS TTL mapping (RFC 9803), but registries do NOT need to deploy RFC 9803 in EPP to implement `ttl0` in RDAP.
- **Client Hydration & Extensibility (Section 4.2):** Auto-hydrating JSON client frameworks should explicitly carve out `"ttl0_data.values"` as a dynamic map rather than fixed schema properties. Clients MUST accept any valid IANA DNS RR type mnemonic and SHOULD periodically refresh their RR type table from IANA.
- **IANA Registration (Section 5):** Registered `"ttl0"` in the `RDAP Extensions` registry (Registry Operator: Any; Specification: RFC 10037; Contact: IETF `iesg@ietf.org`).
- **Security (Section 6):** Inherits RDAP security services from RFC 7481 (STD 95); registry-side authorization and modification policies for TTL values are out of scope (see RFC 9803 Section 6).

## 4. Implementation Checklist

- [ ] Advertise `"ttl0"` in `"rdapConformance"` whenever `"ttl0_data"` is emitted on domain or nameserver objects.
- [ ] Emit provisioned registry TTLs as integer JSON numbers (`0..2147483647`, no decimals/exponents) keyed by uppercase IANA DNS RR type mnemonics.
- [ ] Handle `"ttl0_data.values"` as a dynamic string-to-uint32 map in RDAP clients so newly registered IANA RR types are accepted without schema breakage.
