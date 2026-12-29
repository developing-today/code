# Track A (A931-A933): Compact Denial of Existence in DNSSEC (RFC 9824)

- **Batch**: `21513-b703` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9824](https://www.rfc-editor.org/info/rfc9824/) -- _Compact Denial of Existence in DNSSEC_ (Proposed Standard, September 2025, IETF DNSOP WG; S. Huque, C. Elmerot, O. Gudmundsson; DOI `10.17487/RFC9824`; updates RFC 4034 Section 4.1.2 and RFC 4035 Section 2.3)

## 1. Mechanism and Protocol Constants (A931)

RFC 9824 standardizes an online-signing DNSSEC technique that proves nonexistence using a single minimally covering NSEC (or NSEC3) record in a NODATA-shaped response (`NOERROR`, empty Answer section), shrinking response size, cutting online signing overhead, and preventing zone enumeration.

| Parameter / Code Point   | Value                                                  | Normative Rule                                                        |
| ------------------------ | ------------------------------------------------------ | --------------------------------------------------------------------- |
| Meta-TYPE `NXNAME`       | RR Type `128`                                          | Appears in NSEC/NSEC3 Type Bit Maps to mark nonexistent owner names   |
| EDNS0 Header Flag `CO`   | Bit `1` (_Compact Answers OK_)                         | Signals resolver support for `RCODE=NXDOMAIN` + `NXNAME` restoration  |
| Extended DNS Error (EDE) | Code `30` (`Invalid Query Type`, RFC 8914)             | Optional EDE paired with `FORMERR` on explicit `QTYPE=NXNAME` queries |
| NSEC3 Compact Parameters | `1 0 0 -` (SHA-1, 0 opt-out, 0 extra iter, empty salt) | Next Hashed Owner Name = binary hash + 1                              |

## 2. Authoritative Synthesis Rules (A932)

1. **Nonexistent Domain Name (NSEC)**:
   - Owner name is the queried `<qname>`.
   - Next Domain Name is `\000.<qname>`.
   - Type Bit Map contains exactly `RRSIG NSEC NXNAME`.
2. **Empty Non-Terminal (ENT)**:
   - Owner name is `<qname>`, Next Domain Name is `\000.<qname>`.
   - Type Bit Map contains `RRSIG NSEC` (omitting `NXNAME`), unambiguously distinguishing ENTs from nonexistent names.
3. **Unsigned Delegation / Referral**:
   - Next Domain Name appends a zero octet to the first label (for example, `sub\000.example.com.`) to prevent covering sibling names under the delegation point.
4. **Wildcard Matches**:
   - Online signers dynamically synthesize and sign an exact-match RRSIG for the expanded wildcard answer, obviating a wildcard-covering NSEC record.
5. **NSEC3 Compact Variant**:
   - Uses NSEC3 parameters `1 0 0 -` with Next Hashed Owner Name equal to `hash(qname) + 1`.
   - Type Bit Map contains only `NXNAME` for nonexistent names and is empty for ENTs.
6. **Explicit `QTYPE=NXNAME` Handling**:
   - Authoritative servers **MUST** return `FORMERR` (optionally with EDE code `30`, `Invalid Query Type`).
   - Validating/recursive resolvers **MUST NOT** forward explicit `NXNAME` queries upstream.

## 3. Signaled Response Code Restoration and Trade-Offs (A933)

### EDNS0 `CO` Flag (`Section 5.1`)

- Resolvers supporting RFC 9824 set EDNS0 Header Flag Bit `1` (**`CO`**) on outbound queries.
- When an authoritative server receives `CO=1` for a nonexistent name, it returns `RCODE=NXDOMAIN (3)` with `CO=1` and the signed `NXNAME` NSEC/NSEC3 proof, restoring native `NXDOMAIN` semantics without breaking legacy DNSSEC validators.
- If a resolver caches an `NXDOMAIN` + `NXNAME` response and serves a downstream client that did **not** set `CO=1`, the resolver **MUST** reset `RCODE` to `NOERROR` when relaying the compact proof (or strip/adjust per validator expectations).

### Operational and Security Trade-Offs

- **Aggressive Negative Caching Impact**: Because each minimally covering NSEC spans only a single queried name (`<qname>` to `\000.<qname>`), compact denial precludes RFC 8020/RFC 8198 aggressive negative caching and NXDOMAIN synthesis, increasing authoritative query exposure under Pseudorandom Subdomain (water-torture) DDoS attacks.
- **Online Key Management**: Online signing requires private DNSSEC signing keys on authoritative edge nodes; RFC 9824 recommends low-cost elliptic-curve signing algorithms (such as ECDSA P-256 or Ed25519) to bound CPU exhaustion.

## 4. Verification Checklist

- [ ] Verify nonexistent `<qname>` returns `\000.<qname>` with bitmap `RRSIG NSEC NXNAME` (RR type 128), while ENT omits `NXNAME`.
- [ ] Verify explicit `QTYPE=128` (`NXNAME`) returns `FORMERR` (+ optional EDE 30) and is never forwarded by resolvers.
- [ ] Verify `CO=1` queries receive `RCODE=NXDOMAIN` + `CO=1`, and downstream `CO=0` clients receive `RCODE=NOERROR`.
- [ ] Verify NSEC3 compact mode emits `1 0 0 -` with `hash + 1` and `NXNAME`-only bitmap.
