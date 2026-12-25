# Research Supplement: Track C (C904-C906) -- RFC 9735 LISP Distinguished Name Encoding

- **Batch**: `21513-b683` (`primary-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9735: Locator/ID Separation Protocol (LISP) Distinguished Name Encoding](https://www.rfc-editor.org/info/rfc9735/) (Proposed Standard, February 2025; D. Farinacci, L. Iannone, Ed.; LISP WG)
- **Related Standards**: RFC 9300 (LISP Data Plane), RFC 9301 (LISP Control Plane), RFC 9437 (LISP Pub/Sub), RFC 8060 (LCAF), RFC 3629 (UTF-8)

## 1. Executive Summary

RFC 9735 specifies the wire format and lookup semantics for Address Family Identifier (AFI) 17 ("Distinguished Name") in Locator/ID Separation Protocol (LISP) control messages. Because AFI 17 carries variable-length strings rather than fixed-width IPv4/IPv6 addresses, RFC 9735 defines a NULL-terminated (`0x00`) US-ASCII encoding, bit-length `EID Mask-Len` rules for exact-match and longest-match Mapping System lookups, and Instance-ID scoping to prevent namespace collisions across role discovery, xTR onboarding, and NAT traversal deployments.

## 2. Wire Format & Mapping-System Lookup Rules (C904)

### 2.1 AFI 17 Encoding (Section 3)

- Immediately following the 16-bit `AFI = 17` field, the Distinguished Name is encoded as a variable-length, NULL-terminated (`0x00`) US-ASCII string (preserving the US-ASCII subset of UTF-8 per RFC 3629).
- A NULL octet (`0x00`) MUST appear only once and MUST terminate the string; a bare `0x00` octet after the AFI represents a valid empty (NULL) string, so the encoded value is at least 1 octet long.
- Note that LISP Distinguished Names have no relationship to X.509/PKIX Distinguished Names (RFC 5280).
- **EID-Records**: The `EID Mask-Len` field carries the string length in **bits**, including the trailing `0x00` terminator (for example, `"ietf"` plus `0x00` = 5 octets = 40 bits).
- **Nested LCAF Encodings (RFC 8060)**: When an explicit octet length field is present, it MUST include the `0x00` terminator; if an early `0x00` appears before the end of the field, receivers MAY accept the string and MUST ignore all trailing octets after the first `0x00`.

### 2.2 Exact-Match & Longest-Match Lookups (Section 4)

- `Map-Request` messages for DN EIDs MUST set `EID Mask-Len` to the bit length of the queried string (including `0x00`).
- A proxy `Map-Server` returns an exact match when the registered bit length matches the query, or a less specific registered prefix (longest-match) -- for instance, querying `"ietf.lisp"` (80 bits) matches a registered `"ietf"` (40 bits) and returns `"ietf"` with length 40 bits.

## 3. Collision Control & Production Deployment Patterns (C905)

- **Instance-ID Isolation (Section 6)**: Each distinct DN use case SHOULD register under its own unique LISP Instance-ID, and any multi-purpose Instance-ID MUST define explicit syntax rules to avoid name collisions.
- **Role Discovery & Aggregation (Section 9.1)**: Proxy-ETRs register a shared role DN as an EID alongside their own locators; the Mapping System aggregates them into a common locator-set retrievable via `Map-Request` or LISP Pub/Sub (RFC 9437).
- **Deterministic xTR Onboarding (Section 9.2)**: Registering a dedicated bootstrap DN over UDP immediately upon xTR startup lets the Map-Server authenticate the ETR and open TCP port 4342 for reliable transport without waiting for user traffic or local prefix availability.
- **NAT-Traversal & Self-Documenting RLOCs (Sections 5 & 9.3-9.5)**: Ten years of `lispers.net` production use demonstrated DN encodings for router labels behind NATs, human-readable RLOC annotations, street-to-GPS mappings, and Name-to-Public-Key lookups.

## 4. Relevance to `developing-today/code` (`pkgs/id`) (C906)

1. **Identity/Locator Separation Parallels**: `pkgs/id` separates stable content/entity identifiers from mutable network endpoints; RFC 9735's pattern of aggregating role-based locator sets under a shared symbolic EID maps cleanly to relay/service discovery in peer meshes.
2. **Strict Terminator & Trailing-Byte Handling**: Any variable-length framed string parser in `pkgs/id` admission gates should enforce RFC 9735's defensive boundary rule -- rejecting or strictly ignoring bytes past a terminator and validating explicit length vs. bit-length consistency to prevent parser differential bugs.
3. **Namespace Partitioning**: Scoping symbolic names by Instance-ID reinforces the practice of domain-separating internal bootstrap names, public-key hashes, and user-facing names so registrations never collide.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, all wire-format details match RFC 9735 Sections 3-9, and the file introduces no broken links or non-ASCII characters.
