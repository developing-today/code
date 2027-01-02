# RFC 9798 -- PIM Join/Prune Attributes for LISP Environments Using Underlay Multicast

- **Batch / Track**: `21513-b697` / Track E (`E922-E924`)
- **Primary Source**: [RFC 9798](https://www.rfc-editor.org/info/rfc9798/) (V. Govindan, S. Venaas; PIM WG; June 2025; Experimental; updates RFC 8059; DOI: `https://doi.org/10.17487/RFC9798`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Update Scope and Attribute Semantics (E922)

RFC 9798 updates Section 5.1 of RFC 8059 strictly for the case where the Transport Attribute `Transport` field is `0` (multicast). The Transport Attribute wire syntax and semantics remain unchanged.

- **Receiver RLOC Extension**: The `Receiver RLOC` field of the Receiver ETR RLOC PIM Join/Prune attribute may now carry either:
  - A **unicast IP RLOC** (for unicast-encapsulated LISP multicast flows), or
  - A **multicast IP Receiver RLOC address** (for multicast-encapsulated flows).
- **Underlay Precondition**: A multicast `Receiver RLOC` MUST be used only when the LISP core underlay supports native IP multicast forwarding.

## 2. Overlay-to-Underlay Mapping Modes and ITR Behavior (E923)

Allowing ETRs to signal a multicast `Receiver RLOC` enables flexible overlay-to-underlay group mappings across inter-site LISP deployments (including PxTR range separation and hardware-constrained routers):

| Mapping Mode | Overlay Groups -> Underlay Group(s)                               | Operational Use Case                                                    |
| ------------ | ----------------------------------------------------------------- | ----------------------------------------------------------------------- |
| Many-to-one  | Multiple overlay `(S,G)` / `(*,G)` flows -> single underlay group | Conserves underlay multicast state on hardware-constrained core routers |
| One-to-many  | Single overlay flow -> distinct underlay groups per site/PxTR     | Separates administrative or inter-site PxTR multicast address ranges    |
| One-to-one   | Dedicated underlay group per overlay flow                         | Eliminates unnecessary traffic filtering at receiving ETRs              |

### Explicit Tracking and Outgoing Interface Allocation

- **Source-IP Tracking**: Because `Receiver RLOC` carries a multicast group address rather than the ETR's unicast address, an Ingress Tunnel Router (ITR) performing explicit tracking of joining ETRs MUST use the incoming PIM Join/Prune packet's IP source address, which MUST be an ETR RLOC IP address.
- **Replication State**: The ITR allocates a distinct outgoing interface list entry (per RFC 6831) for each unique underlay multicast mapping signaled for an overlay flow, and MAY enforce local replication rate-limiting to protect forwarding-plane resources.

## 3. Security Considerations and Conformance Checklist (E924)

1. **Rogue Join Mitigation**: Malicious or misconfigured peers injecting PIM Joins with distinct underlay multicast groups can cause group-overlap interference and ITR replication state exhaustion.
2. **Required Protections**: Deploy PIM-SM link-local authentication (RFC 5796), maintain explicit ETR tracking via PIM source IP, and enforce per-ETR-RLOC maximum underlay-group limits.
3. **Backward Compatibility**: Preserve RFC 8059 behavior unchanged whenever `Transport != 0` or when `Receiver RLOC` is unicast.
4. **IANA Considerations**: RFC 9798 requires no IANA actions.

## 4. Related Living Specifications

- [`fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) — Surface 2 (`L519–L790`, 155 data rows across 2a–2d; 112/115 referenced repo paths verified on disk) and companion Surface 4 (`L801–L922`, `107/107` top-level `on.schedule` workflows across `202` `.github/workflows/*.yml` files, with `.github/workflows/id-mark-assets.yml` at `L920` and `.github/workflows/tofu-cloudflare.yml` at `L921`) statically audited at `70c9a1b9d419` (`compiled_by_producer: false`).
- [`patch-series-exchange.md`](../../patch-series-exchange.md) — Flat `r3` producer exchange contract.
