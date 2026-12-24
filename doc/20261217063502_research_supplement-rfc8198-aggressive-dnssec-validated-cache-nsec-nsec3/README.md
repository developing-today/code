# Research Supplement: RFC 8198 -- Aggressive Use of DNSSEC-Validated Cache

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b287` / `offset-producer-seat` / Track E (`E379`-`E381`)
- **Primary Source**: [RFC 8198: Aggressive Use of DNSSEC-Validated Cache](https://www.rfc-editor.org/info/rfc8198/)

## 1. Problem Statement and Core Mechanism

RFC 8198 (July 2017; updates RFC 4035; updated by RFC 9077 on NSEC/NSEC3 TTLs) addresses a fundamental limitation of classic DNS negative caching (RFC 2308), which requires an **exact match** on the queried name/type pair. Under random-subdomain (water-torture) query floods against a DNSSEC-signed zone, exact-match negative caching forces validating recursive resolvers to forward every distinct nonexistent QNAME upstream.

Because DNSSEC-validated `NSEC` and `NSEC3` records cryptographically prove the absence of an entire **range** of names (or types at an existing owner name), RFC 8198 enables validating resolvers to synthesize negative answers (`NXDOMAIN` or `NODATA`) directly from cached validated `NSEC`/`NSEC3` records:

1. **NSEC Range Synthesis (Section 5.1)**:
   - A cached validated `NSEC` record covering the QNAME (plus a cached proof that no covering wildcard exists) allows the resolver to return `NXDOMAIN` immediately without querying authoritative servers.
   - **ENT vs. NXDOMAIN Disambiguation (Appendix B)**: When an `NSEC` record covers a queried name, the resolver checks whether the `NSEC` Next Domain Name field is a subdomain of the queried name. If it is, the queried name is an **Empty Non-Terminal (ENT)** (return `NODATA`), not `NXDOMAIN`.
2. **NSEC3 Range Synthesis (Section 5.2)**:
   - Validating resolvers hash the QNAME using the cached zone's `NSEC3` parameters (algorithm, flags, iterations, salt) and check whether a cached validated `NSEC3` record covers the closest-encloser proof and next-closer hash (and wildcard hash when applicable).
3. **Wildcard Caution (Section 5.3)**:
   - RFC 8198 notes that RFC 4035 Section 4.5 recommends **against** aggressively synthesizing positive wildcard answers solely from cached `NSEC` records, keeping aggressive synthesis focused on negative responses unless strict wildcard validation requirements are satisfied.
4. **Mandatory Safe Fallback (Appendix A)**:
   - If any error occurs while executing aggressive negative cache lookup (for example, inconsistent cached records or hash-limit issues), the resolver **MUST** fall back to normal recursive resolution as though aggressive negative caching were not implemented.

## 2. Operational Benefits and Security Trade-Offs

- **Latency and Authoritative Offload (Section 6)**: Immediate cache-local `NXDOMAIN`/`NODATA` responses reduce client tail latency and shield root, TLD, and authoritative servers from random-subdomain floods.
- **Amplified Cache-Poisoning Blast Radius (Section 9)**: Without aggressive NSEC/NSEC3 use, an attacker who compromises a zone key or injects a forged negative record must repeat the attack per QNAME. With aggressive use, a single forged or prematurely cached covering `NSEC`/`NSEC3` record can suppress resolution for an entire range of new names up to the negative TTL.
- **TTL Discipline (Section 5.4 and RFC 9077)**: Resolvers must cap synthesized response TTLs at the minimum of the covering `NSEC`/`NSEC3` TTL and the zone SOA `MINIMUM` field (refined in RFC 9077).

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the RFC Editor URL resolves and matches RFC 8198 sections cited above.
