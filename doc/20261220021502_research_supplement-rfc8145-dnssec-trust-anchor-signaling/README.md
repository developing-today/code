# Research Supplement: RFC 8145 -- Signaling Trust Anchor Knowledge in DNSSEC

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b422` / Track E / `E559-E561`
- Primary Source: https://www.rfc-editor.org/info/rfc8145/

## Overview

RFC 8145 (D. Wessels, W. Kumari, P. Hoffman; April 2017; Standards Track)
defines mechanisms for validating DNS resolvers to signal which DNSSEC trust
anchor Key Tags (16-bit modular sums of DNSKEY RDATA per RFC 4034 Appendix B)
they have configured. It does not change trust anchor rollover mechanics; it
gives zone operators visibility into trust anchor adoption before retiring an
old KSK.

## Two Signaling Mechanisms

1. **EDNS0 `edns-key-tag` Option (Section 4)**:
   - Assigned EDNS0 option code `14` (`OPTION-LENGTH = 2 * N` bytes for `N`
     16-bit Key Tag values).
   - Validating stub and recursive resolvers SHOULD include `edns-key-tag` in
     the OPT pseudo-RR when originating `DNSKEY` queries for zones where they
     hold trust anchors.
   - Non-validating stub resolvers MUST NOT include `edns-key-tag`.
   - Authoritative responders MAY log received Key Tag values for zone
     operator telemetry and MUST NOT include `edns-key-tag` in any DNS
     response.
2. **Key Tag Query (Section 5)**:
   - Encodes configured Key Tags into a QNAME (`_ta-<hex-tags>.<zone>`) so
     signaling traverses middleboxes or forwarding paths that strip unknown
     EDNS0 options.
   - Validating resolvers SHOULD NOT originate Key Tag queries for non-trust
     anchor zones; non-validating resolvers MUST NOT originate them.
   - Caching resolvers SHOULD cache and reuse responses to Key Tag queries
     like any other DNS response.

## Operational and Security Considerations

- **Forwarder state**: Because recursive forwarders may not retain stub
  resolver EDNS0 state across independent upstream queries, the QNAME-based
  Key Tag Query complements the EDNS0 option.
- **Unauthenticated telemetry**: Key Tag signals are unauthenticated and
  therefore provide directional operational telemetry rather than a
  cryptographic guarantee of client readiness during a root or zone KSK
  rollover.

## Spec-Gen Takeaways

- Enforce the asymmetric wire contract in protocol tests: `edns-key-tag`
  (option code 14) is valid in `DNSKEY` requests from validating resolvers and
  MUST be absent from all DNS responses.
- Validate `OPTION-LENGTH` divisibility by 2 and non-zero Key Tag count when
  parsing EDNS0 option 14.
