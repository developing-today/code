# RFC 10075: The SNAC Router Flag in ICMPv6 Router Advertisement Messages

- **Document:** RFC 10075 (Proposed Standard, October 2026)
- **Author:** J. Hui (Google LLC)
- **Working Group / Area:** 6MAN (IPv6 Maintenance) / Internet Area (INT)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10075/
- **DOI:** https://doi.org/10.17487/RFC10075
- **Related Specifications:** RFC 4861 (Neighbor Discovery), RFC 4919 (6LoWPAN), RFC 5175 (RA Flags Extension Option), RFC 7113 (RA-Guard)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Motivation

Stub Network Auto-Configuring (SNAC) routers connect stub networks (such as 6LoWPAN networks defined in RFC 4919) to an adjacent infrastructure or home transit network without manual configuration. To integrate stub networks with the adjacent link, SNAC routers send ICMPv6 Router Advertisement (RA) messages on the adjacent link.

Prior to RFC 10075, hosts and routers receiving an RA had no explicit wire-level flag distinguishing an RA originated by a SNAC router from an RA originated by a conventional transit router. RFC 10075 defines the **SNAC Router Flag (`S`)** in the ICMPv6 RA Flags Extension Option (RFC 5175) so receivers can identify SNAC-originated RAs unambiguously.

## 2. Wire Format and Flag Allocation

RFC 10075 allocates **bit 6** in the **IPv6 Neighbor Discovery Router Advertisement Flags Extension Option** (RFC 5175):

| Bit Position | Flag Symbol | Description      | Reference |
| ------------ | ----------- | ---------------- | --------- |
| 6            | `S`         | SNAC Router Flag | RFC 10075 |

- **Registry:** IANA `"IPv6 ND Router Advertisement Flags"` (`https://www.iana.org/assignments/icmpv6-parameters`).
- **Bit Value Semantics:**
  - `S = 1`: Reserved exclusively for SNAC routers to mark RAs they originate.
  - `S = 0`: Default value used by all non-SNAC routers and by SNAC routers when the flag is not asserted.

## 3. Normative Behavior

### 3.1 Originating Routers

- **SNAC Routers:** May set bit 6 (`S = 1`) in the RA Flags Extension Option of transmitted Router Advertisements. Exact triggers and policy rules governing when a SNAC router sets `S = 1` are intentionally out of scope of RFC 10075 (deferred to SNAC architecture specifications such as `draft-ietf-snac-simple`).
- **Non-SNAC Devices:** MUST NOT set bit 6 (`S = 1`) in transmitted RAs.

### 3.2 Receiving Hosts and Routers

- **Non-SNAC Receivers:** MUST silently ignore the `S` flag bit in received RA Flags Extension Options, following RFC 4861 Section 4.2 rules for unrecognized or unused flags. Implementations MAY log or cache the flag value for diagnostics.
- **SNAC-Aware Receivers:** Process RAs conditionally based on `S = 1`. Downstream specifications (for example, RFC 10076 for known-local ULA policy insertion) rely on `S = 1` to avoid treating SNAC-advertised PIOs or RIOs as general transit-link prefixes.

## 4. Operational and Security Considerations

### 4.1 Interaction with RA-Guard (RFC 7113)

- If a Layer 2 switch or access point deploys IPv6 RA-Guard (RFC 7113) on ports facing SNAC routers and drops their RAs, transit-network hosts and routers will never observe RAs with `S = 1`.
- Operators integrating SNAC routers into RA-Guard-protected networks must explicitly permit or classify SNAC-originated RAs if stub-network reachability is desired.

### 4.2 Security Considerations

- The security considerations of RFC 4861 Section 11 apply unchanged to ICMPv6 Router Advertisements carrying the `S` flag.
- Because SNAC-aware nodes alter RA processing based on `S = 1`, an on-link attacker capable of spoofing RAs can forge or strip the `S` flag unless link-layer protections (such as SEND or properly scoped RA-Guard policies) are enforced.

## 5. IANA Considerations

- IANA allocated bit `6` (`S - SNAC Router Flag`) in the `"IPv6 ND Router Advertisement Flags"` registry under `https://www.iana.org/assignments/icmpv6-parameters`, referencing RFC 10075.

## 6. Conformance Checklist

1. Encode `S` at bit position `6` of the RFC 5175 RA Flags Extension Option.
2. Ensure non-SNAC routers never set `S = 1`.
3. Ensure non-SNAC receivers silently ignore `S` without discarding the containing RA (logging/caching optional).
4. Expose `S` state to higher-layer address-selection and routing subsystems (such as RFC 10076 known-local ULA filtering) on SNAC-aware hosts.
