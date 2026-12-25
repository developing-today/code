# Research Supplement: RFC 8027 (BCP 207) DNSSEC Roadblock Avoidance (E496-E498)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b375` / `E496-E498` (Track E)
- **Primary Sources**:
  - IETF RFC 8027 (BCP 207), _DNSSEC Roadblock Avoidance_, W. Hardaker, O. Gudmundsson, S. Krishnaswamy (November 2016): https://www.rfc-editor.org/info/rfc8027/
  - IETF Datatracker History for RFC 8027: https://datatracker.ietf.org/doc/rfc8027/history/

## 1. Scope and Problem Model

RFC 8027 (BCP 207) defines diagnostic tests and fallback heuristics for validating DNS resolvers, stub resolvers, and DNSSEC-aware applications operating behind non-compliant middleboxes or broken upstream recursive resolvers. Common roadblocks include middleboxes that drop EDNS0 OPT records, strip DNSSEC records (RRSIG, DNSKEY, DS, NSEC, NSEC3), block TCP/53 or fragmented UDP answers larger than 1220 bytes, or reject unknown RRtypes.

## 2. Diagnostic Test Suite

### 2.1 Recursive Resolver Capability Probes (Section 3.1)

RFC 8027 specifies ordered capability checks against each configured upstream recursive resolver:

1. **Transport and EDNS0**: Supports UDP answers (3.1.1), supports TCP answers (3.1.2; required because many signed responses exceed 1220 bytes), supports EDNS0 with version 0 (3.1.3), and preserves the DO bit in responses (3.1.4).
2. **Validation and DNSSEC RRsets**: Supports the AD bit for DNSKEY algorithms 5 and/or 8 (3.1.5), returns RRSIG records for signed answers (3.1.6), and resolves DNSKEY (3.1.7) and DS (3.1.8) records when DO=1.
3. **Authenticated Denial and Extensibility**: Returns NSEC (3.1.9) and NSEC3 (3.1.10) records on negative answers from appropriately signed zones, handles DNAME chains (3.1.11), checks for permissive/broken validation behavior (3.1.12), and passes unknown RRtypes (3.1.13).

### 2.2 Direct Network Probes (Section 3.2)

When upstream recursive resolvers fail capability checks, a host capable of direct iteration tests outbound reachability:

- Remote UDP over port 53 (3.2.1).
- Remote UDP with IP fragmentation / large answers (3.2.2).
- Outbound TCP over port 53 (3.2.3).

## 3. Fallback Decision Tree and Security Trade-Offs

RFC 8027 outlines an ordered fallback progression:

1. Prefer configured recursive resolvers that pass DNSSEC capability probes.
2. When no configured resolver supports DNSSEC and direct queries are permitted, iterate directly from the DNS root:
   - If the iterated answer is `SECURE` or `BOGUS`, return that authoritative validation result directly.
   - If the iterated answer is `INSECURE`, re-query non-DNSSEC-capable local resolvers and return answers without setting the AD bit so split-view unsigned internal names remain reachable.
3. If neither validating resolvers nor direct iteration succeed, either fail closed with an error and log entry or, only as an explicit policy choice, temporarily disable DNSSEC until the network becomes usable.

### Security Consideration

Temporarily disabling DNSSEC preserves connectivity at the direct cost of integrity and introduces a downgrade/denial-of-service vector if an on-path attacker can induce probe failures to convince the endpoint that DNSSEC is impossible.

## 4. Architecture and Verification Notes

- Keep probe zones deterministic and separate from user traffic; cache probe outcomes per network attachment and re-probe on network change events.
- Enforce EDNS0 UDP payload size fallback and TCP/53 fallback before declaring an upstream resolver unusable.
- Never synthesize the AD bit on responses retrieved from non-validating or split-view fallback paths.
  - IETF RFC 8027 (BCP 207), *DNSSEC Roadblock Avoidance*, W. Hardaker, O. Gudmundsson, S. Krishnaswamy (November 2016): https://www.rfc-editor.org/info/rfc8027/
