# RFC 10102 (BCP 250) -- Guidance to Avoid Carrying RPKI Validation States in BGP Path Attributes

- Source: [RFC 10102](https://www.rfc-editor.org/info/rfc10102/) (Best Current Practice, BCP 250, November 2026)
- Authors: J. Snijders, T. Fiebig, M. A. Stucchi (IETF SIDROPS)
- Tracking: Refs #21513, Refs #18437, Refs #20785

## 1. Normative Operational Guidance

RFC 10102 establishes Best Current Practice (BCP 250) for Border Gateway Protocol (BGP, RFC 4271) operators using Resource Public Key Infrastructure (RPKI, RFC 6480) validation:

- **Core rule (Section 6):** Operators **MUST NOT** signal RPKI-derived validation states using BGP Path Attributes carried over External BGP (EBGP) sessions across administrative boundaries.
- **Covered attributes:** Any community or community-like attribute (or future path attribute) whose change triggers a BGP UPDATE across EBGP, specifically including BGP Communities (RFC 1997), BGP Extended Communities (RFC 4360, including RFC 8097), IPv6 Address Specific BGP Extended Communities (RFC 5701), and BGP Large Communities (RFC 8092).
- **Covered RPKI mechanisms:** BGP Prefix Origin Validation (RFC 6811), Autonomous System Provider Authorization (ASPA), BGPsec (RFC 8205), and any future RPKI-derived validation mechanism.
- **Internal IBGP exception:** If a legacy implementation requires carrying validation states via path attributes between IBGP speakers within a single administrative domain (or EBGP sessions strictly within one administrative domain), the operator **MUST** strip those attributes before announcing NLRI to external EBGP neighbors.

## 2. Failure Triggers and Internet-Wide Churn Risks

Because BGP Path Attributes are unsigned and tied to route propagation, encoding locally significant validation states in EBGP-propagated attributes converts local RPKI or RTR events into global BGP UPDATE floods:

1. **Large-scale ROA issuance or revocation:** Non-minimal `maxLength` ROA changes (RFC 9582 / RFC 9319), coordinated CA updates, key rollover faults, or CA expiration outages.
2. **RPKI cache and RTR client failures (RFC 8210):** Planned/emergency RTR maintenance, cache OOM crashes or I/O flapping, clock drift invalidating certificates, lost CA connectivity, RTR client daemon crashes on incremental updates, credential/address misconfiguration, or shared third-party RTR service outages causing mass transitions from `Valid` to `NotFound`.
3. **Flooding and cascading updates:** With roughly 65% of the ~1,300,000 combined IPv4/IPv6 DFZ prefixes covered by ROAs (mid-2026 data), a single operator losing RTR state can resend over 850,000 BGP routes to neighbors. Because ASes refresh RTR on staggered schedules (e.g., 300-second cycles or 30-minute cache TTLs), a shared outage produces staggered, cascading BGP UPDATE waves across customer cones.
4. **Measured impact:** February 2024 RIPE RIS measurements observed 8% to 10% of global BGP UPDATE messages carrying large-ISP communities signaling `Valid` or `NotFound`, with single ROA changes generating update chains lasting roughly one hour.

## 3. Security and Operational Benefits of Dissociation

- **No actionable external value:** An AS enforcing RPKI drops `Invalid` routes locally and never advertises them; external neighbors only ever receive `Valid` or `NotFound`, and unsigned external attributes reflect stale or inconsistent views of the sender's RPKI cache rather than verifiable state.
- **Attack surface reduction:** Prevents adversaries from amplifying global route churn by repeatedly issuing/revoking their own ROAs or toggling unsigned validation-state communities on re-advertised NLRI.
- **Resource and stability gains:** Reduces PE router RIB memory consumption, preserves BGP route age across ROA/ASPA churn, and isolates RPKI-to-Router (RTR) cache failures from the global routing control plane.
- **IANA:** No IANA actions.
