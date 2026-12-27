# RFC 9929: IGP Unreachable Prefix Announcement (UPA)

- **RFC:** [RFC 9929](https://www.rfc-editor.org/info/rfc9929/)
- **DOI:** `10.17487/RFC9929`
- **Status:** Proposed Standard (IETF Standards Track, LSR WG / Routing Area)
- **Published:** February 2026
- **Authors:** P. Psenak (Ed., Cisco), C. Filsfils (Cisco), D. Voyer (Cisco), S. Hegde (HPE), G. Mishra (Verizon)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

In multi-area or multi-domain link-state IGP networks (IS-IS, OSPFv2, OSPFv3), Area Border Routers (ABRs) and ASBRs summarize prefixes to improve scalability. Summarization hides the loss of an individual component prefix from remote areas, preventing fast-convergence triggers such as BGP Prefix-Independent Convergence (BGP PIC Edge) or graceful traffic drain during planned maintenance.

RFC 9929 defines **Unreachable Prefix Announcement (UPA)**: a backward-compatible mechanism using two explicit flags (`U-Flag` and `UP-Flag`) combined with non-routable infinity metrics so ABRs/ASBRs can transiently signal that a summarized prefix has become unreachable without requiring every router in the area to upgrade.

## 2. UPA Generation and Lifecycle (Section 2)

An ABR or ASBR MAY originate a UPA for a prefix covered by its summary when:

- A previously reachable component prefix becomes unreachable; or
- Planned maintenance is signaled (IS-IS OVERLOAD bit, OSPFv2 H-bit per RFC 8770, OSPFv3 R-bit per RFC 5340, or metric crossing a configured threshold).

Operational rules:

- Generation and propagation SHOULD be disabled by default and gated by configuration knobs (with optional prefix filtering, e.g., host prefixes or SRv6 locators).
- UPA is an **event-driven transient signal**, not persistent state: the originator MUST withdraw the UPA when reachability returns or metric drops below threshold, and SHOULD withdraw it after a configurable lifetime even if unreachability persists.
- Implementations SHOULD provide a cap on simultaneous originated UPAs. In IS-IS, UPAs are RECOMMENDED to be placed in dedicated LSPs to minimize flooding churn.

## 3. Protocol Signaling and Propagation

### 3.1 IS-IS (Section 3, IANA Section 7.1)

- **Metric requirement:** UPA prefixes MUST be advertised with a metric strictly greater than `MAX_PATH_METRIC` / `MAX_V6_PATH_METRIC` (`0xFE000000`, per RFC 5305 / RFC 5308), ensuring non-upgraded routers exclude them from SPF while still flooding them.
- **Supported TLVs:** All prefix-reachability TLVs in the RFC 7370 registry (e.g., Extended IP Reachability, IPv6 IP Reachability, MT IP/IPv6 Reach, SRv6 Locator RFC 9352, Flex-Algo IPv4/IPv6 Prefix Reachability RFC 9502).
- **Flags in IPv4/IPv6 Extended Reachability Attribute Flags (RFC 7794):**
  - **Bit 5 -- `U-Flag`:** Unreachable Prefix Flag.
  - **Bit 6 -- `UP-Flag`:** Unreachable Planned Prefix Flag.
- **Validation:** Originators MUST NOT set `UP-Flag` without `U-Flag`. Receivers MUST ignore `UP-Flag` if `U-Flag` is unset, and MUST ignore both flags if metric `<= 0xFE000000`.
- **Inter-level propagation (Section 3.3):** L1/L2 routers propagating UPAs MUST waive normal reachability prerequisites and MUST preserve the original metric value without adding cost to the originator.

### 3.2 OSPFv2 and OSPFv3 (Section 4, IANA Section 7.2)

- **Metric & Age:** Originators MUST set LSA age `< MaxAge` and metric = `LSInfinity` (`0xFFFFFF`).
- **Flags in Prefix Extended Flags Sub-TLV (RFC 9792):**
  - **Bit 0 -- `U-Flag`:** Unreachable Prefix Flag.
  - **Bit 1 -- `UP-Flag`:** Unreachable Planned Prefix Flag.
- **OSPFv2 (Section 4.2.1):** Carried in OSPFv2 Extended Prefix TLV (RFC 7684); default algorithm 0 prefixes MUST also be advertised in base Summary-LSA, AS-external-LSA, or NSSA-LSA with `LSInfinity`. Both flags MUST be ignored if metric != `LSInfinity`.
- **OSPFv3 (Section 4.2.2):** Carried in OSPFv3 Extended LSAs (RFC 8362: E-Inter-Area-Prefix, E-AS-External, E-Type-7; plus SRv6 Locator LSA RFC 9513). Requires BOTH metric == `LSInfinity` AND the `NU-bit` set in `PrefixOptions` of the parent TLV; if either is missing, both flags MUST be ignored.
- **Inter-area propagation (Section 4.3):** ABRs/ASBRs propagating UPAs waive source-area reachability checks and MUST preserve `LSInfinity` without adding originator cost.

## 4. Receiver Processing, Partitions, and Security (Sections 5, 6, 8)

- **Receiver processing (Section 5):** Optional and configuration-controlled. Because UPAs are withdrawn after a finite lifetime, applications MUST NOT infer restored reachability from the absence of a UPA.
- **Area/domain partitions (Section 6):** UPA does not solve area/domain partitions and does not worsen them; it may help remote nodes steer to an alternate egress outside a partitioned area if one exists.
- **Security Considerations (Section 8):** False UPA injection carries the same risk profile as other forged IGP advertisements and is mitigated via standard IS-IS (RFC 5304, RFC 5310, RFC 7794), OSPFv2 (RFC 2328, RFC 7474, RFC 7684), and OSPFv3 (RFC 5340, RFC 4552, RFC 8362) cryptographic authentication.
