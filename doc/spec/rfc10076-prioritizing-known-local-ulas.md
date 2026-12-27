# RFC 10076: Prioritizing Known-Local IPv6 ULAs Through Address Selection Policy

- **Document:** RFC 10076 (Proposed Standard, November 2026)
- **Authors:** N. Buraglio, T. Chown, J. Duncan
- **Working Group / Area:** 6MAN (IPv6 Maintenance) / Internet Area (INT)
- **Updates:** RFC 6724 (Default Address Selection for Internet Protocol Version 6)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10076/
- **DOI:** https://doi.org/10.17487/RFC10076
- **Related Specifications:** RFC 4191 (RIOs), RFC 4193 (ULAs), RFC 6724, RFC 7526 (6to4 Anycast Deprecation), RFC 8028 (First-Hop Router Selection), RFC 10075 (SNAC Router Flag)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Motivation

Under RFC 6724, IPv6 Unique Local Addresses (`fc00::/7`) carried lower precedence (`3`) than IPv4-mapped IPv6 addresses (`::ffff:0:0/96`, precedence `35`), causing dual-stack hosts to prefer IPv4 over IPv6 ULAs even when communicating with destinations inside the same local administrative domain. RFC 10076 updates RFC 6724 with three coordinated changes:

1. An updated Default Policy Table that elevates `fc00::/7` above IPv4 and introduces a high-precedence known-local ULA class (`$known_local/4x`, precedence `45`, label `14`).
2. Elevation of RFC 6724 Source Address Selection **Rule 5.5** from optional to **MUST**.
3. Mandatory automatic insertion and lifecycle management of **known-local ULA prefixes** (`fd00::/8`) into the policy table (elevated from MAY to MUST).

## 2. Updated Default Policy Table (Updates RFC 6724 Section 2.1)

| Prefix            | Precedence | Label | Role / Change Summary                                    |
| ----------------- | ---------- | ----- | -------------------------------------------------------- |
| `::1/128`         | 50         | 0     | Loopback (unchanged)                                     |
| `$known_local/4x` | 45         | 14    | Dynamically inserted known-local `fd00::/8` ULA prefixes |
| `::/0`            | 40         | 1     | Global Unicast IPv6 (GUA)                                |
| `fc00::/7`        | 30         | 13    | Non-local ULAs (elevated above IPv4)                     |
| `::ffff:0:0/96`   | 20         | 4     | IPv4-mapped IPv6 addresses                               |
| `2002::/16`       | 5          | 2     | 6to4 (demoted to match Teredo per RFC 7526)              |
| `2001::/32`       | 5          | 5     | Teredo                                                   |
| `::/96`           | 1          | 3     | Deprecated IPv4-compatible                               |
| `fec0::/10`       | 1          | 11    | Deprecated site-local                                    |
| `3ffe::/16`       | 1          | 12    | Deprecated 6bone                                         |

### 2.1 Intended Address-Pair Selection Outcomes

- **Known-local ULA-to-ULA vs. GUA-to-GUA:** Known-local ULA-ULA wins (`45` vs. `40`, matching label `14`).
- **Known-local ULA-to-ULA vs. IPv4-to-IPv4:** Known-local ULA-ULA wins (`45` vs. `20`).
- **GUA-to-GUA vs. non-local ULA-to-ULA:** GUA-GUA wins (`40` vs. `30`).
- **IPv4-to-IPv4 vs. ULA-to-GUA:** IPv4-IPv4 wins because matching label `4` takes precedence over mismatched labels (`14` or `13` vs. `1`) under RFC 6724 Rule 5.

## 3. Mandatory Rule 5.5 Support

- RFC 10076 removes the RFC 6724 exception that allowed nodes to omit Rule 5.5.
- All IPv6 nodes **MUST** implement Rule 5.5 (prefer source addresses in a prefix advertised by the selected next-hop router), tracking the mapping between next-hop routers and advertised prefixes in accordance with RFC 8028.

## 4. Automatic Known-Local ULA Policy Insertion (`fd00::/8`)

Automatic insertion applies only to `fd00::/8`; known-local insertion for `fc00::/8` is undefined.

### 4.1 Discovery and Insertion Rules

1. **SNAC Exclusion (Rule 1):** Nodes **MUST** ignore any Route Information Option (RIO, RFC 4191) or Prefix Information Option (PIO) received in an ICMPv6 Router Advertisement that has the SNAC Router Flag (`S = 1`, RFC 10075) set.
2. **RIO Precedence (Rule 2):** RIOs within `fd00::/8` are the preferred source of known-local prefixes and override PIOs or interface-derived assumptions.
3. **RIO Length Filter (Rule 3):** RIOs within `fd00::/8` with prefix length `/40` or longer (`>= /40`) **MUST** be inserted; RIOs shorter than `/40` **MUST NOT** be inserted.
4. **PIO Fallback (Rule 4):** PIOs within `fd00::/8` not already covered in the policy table **MUST** be inserted with an assumed prefix length of `/48`, regardless of PIO flag bits.
5. **Interface Address Fallback (Rule 5):** Configured interface ULA addresses within `fd00::/8` (for example, static or DHCPv6 non-SLAAC addresses) not already covered **MUST** be inserted with an assumed prefix length of `/48`, **EXCEPT** when the address was generated from a PIO observed exclusively in SNAC-flagged RAs (`S = 1`).

### 4.2 Entry Attributes, Lifecycle, and Controls

- **Attributes:** Every automatically inserted known-local ULA entry **MUST** have **label `14`** and **precedence `45`**.
- **Removal:** Entries **MUST** be removed when their originating RIO/PIO expires or when the interface address is removed and no covering RIO or PIO remains active.
- **Administrative Controls:** Automatic known-local ULA insertion **MUST** default to enabled (ON); implementations **SHOULD** provide an administrative toggle to disable it.
- **Observability:** Dynamically inserted entries **MUST** be visible when administrators or tools inspect the active address selection policy table.

## 5. Operational, Security, and IANA Considerations

- **Border Filtering and DNS Hygiene:** RFC 10076 reinforces RFC 4193 Section 4.3 (filter ULA prefixes at site boundaries and return ICMPv6 Destination Unreachable) and RFC 4193 Section 4.4 (do not publish ULAs in global public DNS).
- **IANA Considerations:** RFC 10076 requires no IANA actions.

## 6. Conformance Checklist

1. Ship the updated Default Policy Table with `fc00::/7` at precedence `30` / label `13`, `::ffff:0:0/96` at `20` / `4`, and `2002::/16` at `5` / `2`.
2. Enforce RFC 6724 Rule 5.5 unconditionally with RFC 8028 next-hop-to-prefix tracking.
3. Implement automatic `fd00::/8` known-local insertion (precedence `45`, label `14`) honoring SNAC `S = 1` exclusion, RIO `>= /40` preference, `/48` PIO/interface fallback, expiration cleanup, default-ON toggle, and policy-table visibility.
