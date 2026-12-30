# RFC 9951: Export of Delay Performance Metrics in IP Flow Information Export (IPFIX)

- **RFC:** 9951
- **Title:** Export of Delay Performance Metrics in IP Flow Information Export (IPFIX)
- **Status:** Proposed Standard (IETF Standards Track)
- **Stream / Area / Working Group:** IETF / Operations and Management Area (OPS) / OPSAWG
- **Published:** April 2026
- **Authors:** T. Graf (Swisscom), B. Claise (Huawei), A. Huang-Feng (INSA-Lyon)
- **DOI:** `10.17487/RFC9951`
- **Source:** https://www.rfc-editor.org/info/rfc9951/

## 1. Purpose and On-Path Telemetry Architecture

RFC 9951 specifies four new IPFIX (RFC 7011) Information Elements (IEs) and four corresponding IANA Registered Performance Metrics (RFC 8911) to export **On-Path one-way delay** at Operations, Administration, and Maintenance (OAM) transit and decapsulating nodes. Using an On-Path Telemetry protocol (such as IOAM per RFC 9197 / RFC 9326 or Enhanced Alternate Marking per RFC 9343 / RFC 9947), the OAM encapsulating node stamps each packet on ingress, and transit or decapsulating nodes compute the delay delta in **postcard mode** and aggregate it directly into IPFIX Flow Records (RFC 7015).

## 2. Registered Performance Metrics and IPFIX Information Elements (Sections 3, 4, 6)

| Perf Metric ID | Performance Metric Name                       | IPFIX ElementID | IPFIX Information Element        | Abstract Data Type | Semantics      |
| -------------- | --------------------------------------------- | --------------- | -------------------------------- | ------------------ | -------------- |
| `27`           | `OWDelay_HybridType1_IP_RFC9951_Seconds_Mean` | `530`           | `pathDelayMeanDeltaMicroseconds` | `unsigned32`       | `deltaCounter` |
| `28`           | `OWDelay_HybridType1_IP_RFC9951_Seconds_Min`  | `531`           | `pathDelayMinDeltaMicroseconds`  | `unsigned32`       | `deltaCounter` |
| `29`           | `OWDelay_HybridType1_IP_RFC9951_Seconds_Max`  | `532`           | `pathDelayMaxDeltaMicroseconds`  | `unsigned32`       | `deltaCounter` |
| `30`           | `OWDelay_HybridType1_IP_RFC9951_Seconds_Sum`  | `533`           | `pathDelaySumDeltaMicroseconds`  | `unsigned64`       | `deltaCounter` |

- **Conditional distribution (Section 4.4):** All four statistics are computed strictly over packets with finite one-way delay (excluding undefined delays per RFC 3393 / RFC 6703), expressed in microseconds (`decimal64` with `fraction-digits = 9` / 1.0 ns resolution in the registry template, lossless conversion to/from 64-bit NTP timestamps per RFC 5905).
- **Collector-side mean calculation (Section 7.2):** To reduce per-packet Metering Process overhead on exporters, nodes can export `pathDelaySumDeltaMicroseconds(533)` (`unsigned64`, avoiding 32-bit wraparound at >42,949 packets for 100 ms paths) and let the Collector divide by `packetDeltaCount(2)`. Reduced-size encoding (RFC 7011 Section 6.2) MAY be used when 32 bits suffice.

## 3. Operational, Correlation, and Security Considerations (Sections 5, 7, 8)

- **Flow correlation (Section 5):** Delay IEs combine with `ingressInterface(10)`, `egressInterface(14)`, `egressPhysicalInterface(253)`, `ipNextHopIPv4Address(15)` / `ipNextHopIPv6Address(62)`, `mplsTopLabelIPv4Address(47)`, `srhActiveSegmentIPv6(495)`, and BGP community IEs (`485`, `488`, `491`) to isolate hop-by-hop and service-class delay.
- **Clock synchronization and timestamp point (Sections 4.4.2.6, 7.1, 7.5):** Requires synchronized clocks across the OAM domain (e.g., NTP per RFC 5905; precision per RFC 5153 Section 4.5). Implementations should document the exact forwarding-plane timestamping point (receive vs. transmit).
- **Measurement interval (Section 7.4):** Long-running flows may obscure bursty delay unless the Metering Process uses a shorter expiration timeout (RFC 5470 Section 5.1.1).
- **Security (Section 8):** Exported delay metrics can expose sensitive topology/business data; IPFIX Collectors MUST authenticate trusted Exporters and protect IPFIX transport integrity and confidentiality per RFC 7011 Section 11 and BCP 195 (RFC 8996 / RFC 9325).
