# RFC 10078: Problem Statement, Gap Analysis, and Requirements for Intra-Domain Source Address Validation

- **Document:** RFC 10078 (Informational, October 2026)
- **Authors:** L. Qin, D. Li, J. Wu, M. Huang, N. Geng
- **Working Group / Area:** SAVNET (Source Address Validation in Intra-domain and Inter-domain Networks) / Routing Area (RTG)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10078/
- **DOI:** https://doi.org/10.17487/RFC10078
- **Related Specifications:** RFC 2827 (BCP 38 Ingress Filtering), RFC 3704 (BCP 84 uRPF)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Applicability

RFC 10078 defines the problem statement, gap analysis, and informational requirements for **intra-domain (intra-AS) Source Address Validation (SAV)**.

- **In Scope:** SAV enforced on AS router external interfaces facing single hosts, host sets, or customer networks that do not operate their own Autonomous System (using either AS-assigned prefixes or Bring-Your-Own-IP / BYOIP prefixes).
- **Out of Scope:** Inter-AS peering/transit interfaces (covered by inter-domain SAV) and internal router-to-router links inside the AS.

## 2. Problem Dimensions (Section 2)

Existing intra-domain SAV deployments trade off three operational failure modes:

1. **Improper Block (False Positive):** Legitimate packets carrying valid source addresses are dropped because the SAV table lacks an accurate prefix-to-interface mapping.
2. **Improper Permit (False Negative):** Spoofed packets carrying forged source addresses are admitted because the SAV filter is overly permissive.
3. **Operational Overhead:** High manual configuration and ongoing maintenance burden required to keep static filters synchronized with topology and prefix changes.

## 3. Gap Analysis of Existing Mechanisms (Sections 3 and 4)

| Mechanism               | Primary Strength                                   | Core Intra-Domain Gap                                                                                   |
| ----------------------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Ingress ACLs (RFC 2827) | Exact per-interface control when static            | High manual maintenance overhead; lacks authoritative automatic prefix updates in dynamic networks      |
| Loose uRPF (RFC 3704)   | Zero false positives for routed prefixes           | Sacrifices interface directionality; causes improper permits for any prefix present anywhere in the FIB |
| Strict uRPF (RFC 3704)  | Automated and directional for symmetric topologies | Causes improper blocks under Asymmetric Routing (Section 4.1) and Hidden Prefixes (Section 4.2)         |

### 3.1 Strict uRPF Gap Scenario 1: Asymmetric Routing (Section 4.1)

When a multi-homed customer network (without an AS) announces or receives disjoint inbound prefixes across two edge routers -- for example, `2001:db8:0::/56` inbound via Router 1 and `2001:db8:0:100::/56` inbound via Router 2 -- outbound traffic sourced from `2001:db8:0::/56` may legitimately exit toward Router 2. Strict uRPF on Router 2 checks only the local FIB best path for `2001:db8:0::/56` (which points toward Router 1) and improperly blocks the legitimate customer packet.

### 3.2 Strict uRPF Gap Scenario 2: Hidden Prefix (Section 4.2)

Legitimate customer or service traffic may originate from source prefixes that are intentionally absent from the local AS intra-domain routing table, such as:

- Content Delivery Network (CDN) Direct Server Return (DSR) anycast service addresses.
- Multi-homed external provider address space routed inbound elsewhere.

Because these prefixes do not appear in the edge router FIB on the receiving interface, Strict uRPF improperly blocks the traffic.

## 4. Requirements for New Intra-Domain SAV Mechanisms (Section 5)

RFC 10078 specifies five informational requirements for next-generation intra-domain SAV solutions without mandating specific wire protocols or routing extensions:

1. **Accurate Validation (Section 5.1):** Reduce both improper blocks and improper permits by incorporating SAV-specific prefix-to-interface information beyond what is derivable from the local forwarding table (FIB) alone.
2. **Automatic Updates (Section 5.2):** Automatically propagate and converge SAV rule updates as customer prefixes, attachments, or routing topologies change, minimizing manual ACL churn.
3. **Incremental Deployment Support (Section 5.3):** Deliver measurable anti-spoofing value when deployed on only a subset of an AS's external customer-facing interfaces without requiring flag-day network-wide upgrades.
4. **No Adverse Impact on Routing Convergence and Fast Reroute (Section 5.4):** Ensure SAV control-plane signaling and table updates do not degrade IGP/BGP convergence time or Fast Reroute (FRR) behavior.
5. **Authentication of Information Used for SAV (Section 5.5):** Verify the integrity and authenticity of SAV-specific control information (or rely on established operational trust boundaries) so attackers cannot inject forged SAV rules.

## 5. Security and IANA Considerations

- **Security Considerations:** RFC 10078 introduces no new protocol mechanisms and therefore introduces no new security threats beyond those inherent to SAV information authenticity (Section 5.5).
- **IANA Considerations:** None.

## 6. Conformance and Architecture Review Checklist

1. Scope intra-domain SAV rule generation strictly to host-facing and no-AS customer-facing external interfaces.
2. Validate new SAV designs against both Asymmetric Routing and Hidden Prefix (DSR / BYOIP) test topologies.
3. Verify automatic rule updates, partial-deployment efficacy, zero FRR/convergence regression, and authenticated SAV data distribution.
