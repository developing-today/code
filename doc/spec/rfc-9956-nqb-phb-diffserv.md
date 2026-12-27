# RFC 9956: A Non-Queue-Building Per-Hop Behavior (NQB PHB) for Differentiated Services

## Document Metadata

- **RFC Number:** 9956
- **Title:** A Non-Queue-Building Per-Hop Behavior (NQB PHB) for Differentiated Services
- **Category:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** Transport and Services Working Group (TSVWG) / Web and Internet Transport (WIT)
- **Published:** May 2026
- **Updates:** RFC 8325 (Mapping Diffserv to IEEE 802.11)
- **Authors:** G. White (CableLabs), T. Fossati (Linaro), R. Geib (Deutsche Telekom)
- **DOI:** `10.17487/RFC9956`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9956/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Architectural Model

RFC 9956 specifies the **Non-Queue-Building Per-Hop Behavior (NQB PHB)**, a shallow-buffered, best-effort Diffserv service designed as a peer to the Default deep-buffered best-effort PHB (RFC 2474). NQB isolates smooth, low-data-rate, application-limited microflows (such as interactive voice, game sync packets, DNS lookups, and real-time IoT telemetry) from delay, jitter, and packet loss caused by Queue-Building (QB) capacity-seeking flows (e.g., Reno, CUBIC, or bursty senders).

### Key Design Distinctions

- **No Prioritization and No Aggregate Rate Policing:** Unlike Expedited Forwarding (EF, RFC 3246), NQB receives **equivalent forwarding preference** to Default traffic and has no guaranteed minimum rate. This aligns sender incentives: QB flows gain no extra throughput by mis-marking as NQB and risk loss or reordering in the shallow NQB buffer.
- **L4S Compatibility (Section 3.3):** NQB operates independently of L4S (RFC 9330), but NQB-marked traffic can share the Low-Latency queue of an L4S DualQ Coupled AQM node (RFC 9332). NQB network functions **MUST** treat NQB-marked packets uniformly regardless of the IP ECN field value (Section 5.4).

## 2. IANA DSCP Assignment (Section 8)

| Registry                                        | Name  | Binary   | Decimal  | Pool / Policy                       |
| ----------------------------------------------- | ----- | -------- | -------- | ----------------------------------- |
| Differentiated Services Field Codepoints (DSCP) | `NQB` | `101101` | **`45`** | Pool 3 (`xxxx01`), Standards Action |

## 3. NQB Sender Requirements (Section 4)

A unidirectional microflow is eligible for DSCP `45` (NQB) only if:

1. **Low Application-Limited Rate:** Data rate does not exceed roughly **1% of typical network path capacity** (e.g., `<= 500 kbps` for typical >= 50 Mbps broadband links).
2. **Smooth / Paced Transmission:** Total IP bytes sent over any interval `T` satisfy:
   `bytes(T) <= (R * T) + MTU`
   where `R` is the maximum eligible rate in bytes/sec.
3. **Prohibition on Mis-Marking:** Applications whose microflows exceed this bound **MUST NOT** mark packets with the NQB DSCP (they may instead use scalable congestion control per RFC 9331).
4. **Congestion Safety:** NQB senders remain fully subject to Internet congestion-response and circuit-breaker requirements (RFC 8085, RFC 8083).

## 4. Network Node PHB Requirements (Section 5)

- **Separate Shallow Queue (Section 5.1):** A node supporting NQB **MUST** provide a queue separate from Default with a buffer significantly smaller than Default's buffer (**RECOMMENDED `<= 10 ms`** at the shared NQB/Default egress rate).
- **Equal Forwarding Preference:** NQB and Default queues **SHOULD** share capacity equally (e.g., Deficit Round-Robin with equal weights, or up to 50% NQB weight under a shared parent rate shaper). Aggregate NQB traffic **SHOULD NOT** be rate-policed separately from Default.
- **Configurable Classifier & Counters:** Nodes **SHOULD** classify DSCP `45` to NQB by default, **MUST** allow DSCP reconfiguration, and **MUST** expose packet/drop statistics to detect mis-marking abuse.
- **Traffic Protection (Section 5.2):** Bottleneck nodes **SHOULD** implement a per-microflow traffic protection function (e.g., DOCSIS QProt per RFC 9957 or a 1%-of-egress per-flow policer) based strictly on arrival/queuing behavior -- **SHOULD NOT** use ports or IP addresses -- to reclassify (or discard) misbehaving flows. State exhaustion **MUST NOT** crash the node.

## 5. Operational & Inter-Domain Rules (Section 6)

- **Non-NQB Nodes (Section 6.2):** Treat DSCP `45` as Default/Elastic Treatment Aggregate and **SHOULD NOT** re-mark it so downstream NQB hops can still act on it.
- **Non-DS-Capable Interconnects (Section 6.4.1):** Because legacy Wi-Fi APs map DSCP `45` to Video (`AC_VI`), upstream domains delivering to non-DS-capable domains **SHOULD** either re-mark DSCP `45` to `0` by default (configurable), apply traffic protection that re-marks/drops offenders, or police/shape aggregate NQB to **5% of interconnect rate** (policer burst ~100 ms; shaper burst ~10 ms, buffer <= 50 ms).
- **Reordering-Sensitive Tunnels (Section 6.5):** For IPsec (RFC 4301) or L2TP (RFC 2661), re-mark the outer header to non-NQB (e.g., Default) and use the Diffserv **pipe model** (RFC 2983).
- **Lower-Rate Links (Section 6.6):** On links below 10% of typical path rates, **RECOMMENDED** to disable NQB and carry DSCP `45` in the Default queue without re-marking.

## 6. SDO Mappings and Updates to RFC 8325 (Section 7)

- **DOCSIS (Section 7.1):** Separate Low-Latency queue sharing the subscriber's rate-shaped service capacity with Classic.
- **Mobile 3GPP (Section 7.2):** Map NQB to a dedicated low-latency non-GBR bearer (`QCI 7` in LTE, `5QI 7` in 5G).
- **Wi-Fi / IEEE 802.11 Updates to RFC 8325 (Sections 7.3, 7.3.2):**
  - Renames RFC 8325 Section 4.2.9 to `"Standard and Non-Queue-Building"`.
  - **RECOMMENDED:** Map NQB (DSCP `45`) to a separate queue in `AC_BE` (Best Effort) at **UP 0** (or **MAY** use **UP 3** if hardware cannot add a second UP 0 queue).
  - **Fallback for Legacy Wi-Fi:** If neither provides a separate queue in `AC_BE`, map DSCP `45` to **UP 5** (`AC_VI`), matching default 3-MSB mapping (`0b101`).
  - Updates RFC 8325 Section 5.3 to note DSCP `45` as an exception encoding best-effort service.

## 7. Implementation Checklist

- [ ] Classify DSCP `45` (`0b101101`) into a dedicated shallow queue (`<= 10 ms`) sharing capacity equally with Default.
- [ ] Expose NQB queue packet and drop counters; ensure ECN-independent treatment inside NQB traffic protection.
- [ ] Implement or integrate per-microflow traffic protection (e.g., RFC 9957 QProt) with safe state-exhaustion fallback.
- [ ] Apply RFC 8325 updates on Wi-Fi APs (prefer separate `AC_BE` UP 0/UP 3 queue; fall back to UP 5).

## 8. References

- RFC 2474: Definition of the Differentiated Services Field (DS Field)
- RFC 2475: An Architecture for Differentiated Services
- RFC 8325: Mapping Diffserv to IEEE 802.11 (Updated by RFC 9956)
- RFC 9330 / RFC 9331 / RFC 9332: L4S Architecture, ECN Protocol, and DualQ Coupled AQM
- RFC 9957: The DOCSIS Queue Protection Algorithm to Preserve Low Latency
