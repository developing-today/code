# RFC 5155 -- DNSSEC Hashed Authenticated Denial of Existence (NSEC3)

- **Track / Cells**: Track E (`E448`, `E449`, `E450`)
- **Primary Source**: B. Laurie, G. Sisson, R. Arends, and D. Blacka, _RFC 5155: DNS Security (DNSSEC) Hashed Authenticated Denial of Existence_ (Standards Track, March 2008): https://www.rfc-editor.org/info/rfc5155/

## Protocol Purpose & Record Design

RFC 5155 defines the **NSEC3** and **NSEC3PARAM** resource records as an alternative to NSEC (RFC 4034) for authenticated denial of existence in DNSSEC. By ordering and chaining cryptographic hashes of owner names rather than plaintext owner names, NSEC3 raises the cost of trivial zone enumeration ("zone walking") and optionally allows large delegation-centric zones to omit unsigned delegations from the NSEC3 chain via **Opt-Out**.

### 1. NSEC3 RDATA Fields (Section 3)

- **Hash Algorithm** (8-bit unsigned integer): Identifies the cryptographic hash function (value `1` = SHA-1).
- **Flags** (8-bit field): Defines only the least-significant bit, the **Opt-Out** flag (`1` means the NSEC3 record may cover zero or more unsigned delegations; `0` means it covers zero unsigned delegations).
- **Iterations** (16-bit unsigned integer, 0..65535): Number of _additional_ hash rounds performed beyond the initial hash.
- **Salt Length** (8-bit, 0..255) & **Salt**: Optional binary salt appended to each hash input; represented as `-` in presentation format when length is `0`.
- **Hash Length** (8-bit) & **Next Hashed Owner Name**: Base32hex-encoded hash of the next owner name in hash order, forming a circular chain across the zone.
- **Type Bit Maps**: Identifies the RRsets present at the original (unhashed) owner name, using the same encoding as NSEC.

### 2. NSEC3PARAM RR and Hash Calculation (Sections 4 & 5)

- **`NSEC3PARAM`** sits at the zone apex to inform authoritative servers which NSEC3 chain parameters (Hash Algorithm, Iterations, Salt) to use when generating negative responses. Its `Flags` field MUST be zero (any `NSEC3PARAM` with non-zero flags MUST be ignored).
- **Wildcard hashing**: Wildcard owner names are hashed in their original unexpanded canonical wire form including the `*` label (RFC 4034 Section 6.2).
- **Closest encloser proof**: Proving `NXDOMAIN` requires (a) an NSEC3 matching the **closest encloser**, (b) an NSEC3 covering the **next closer** name (one label below the closest encloser), and (c) an NSEC3 covering the wildcard at `*.<closest-encloser>`.

### 3. Opt-Out Trade-offs (Section 6)

- Opt-Out NSEC3 records cover only hashed owner names or hashed next-closer names of insecure delegations, avoiding NSEC3 signing overhead for millions of unsigned delegations in TLD zones.
- Trade-off: In an Opt-Out span, a validating resolver cannot distinguish between a nonexistent name and an unsigned delegation without additional context, weakening denial-of-existence guarantees for unsigned delegations.
- **Primary Source**: B. Laurie, G. Sisson, R. Arends, and D. Blacka, *RFC 5155: DNS Security (DNSSEC) Hashed Authenticated Denial of Existence* (Standards Track, March 2008): https://www.rfc-editor.org/info/rfc5155/
- **Iterations** (16-bit unsigned integer, 0..65535): Number of *additional* hash rounds performed beyond the initial hash.
