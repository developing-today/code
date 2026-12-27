# RFC 9913: Reliable and Available Wireless (RAW) Technologies

- **Status:** Informational (April 2026)
- **Category:** IETF Consensus (Deterministic Networking Working Group, Routing Area)
- **Authors:** P. Thubert (Ed.), D. Cavalcanti, X. Vilajosana, C. Schmitt, J. Farkas
- **DOI:** `10.17487/RFC9913`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9913/
- **Companion Architecture:** RFC 9912 (RAW Architecture), RFC 8655 (DetNet)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9913 surveys four short- and middle-range wireless technologies suitable for carrying Deterministic Networking (DetNet) and Reliable and Available Wireless (RAW) flows: **IEEE 802.11 (Wi-Fi 6/7 and 60 GHz mmWave)**, **IEEE 802.15.4 Time-Slotted Channel Hopping (TSCH / 6TiSCH)**, **3GPP 5G**, and the **L-band Digital Aeronautical Communications System (LDACS)**. It evaluates how each technology provides shared time synchronization, scheduled resource allocation, and spatial/time/frequency diversity.

## 2. Cross-Technology Enablers (Section 3)

- **Scheduling for Reliability:** Tight time-slotted scheduling eliminates contention, IFS/back-off overhead, and hidden-terminal collisions, achieving 60--70% critical traffic utilization and enabling deep sleep for multi-year IoT battery life.
- **Shared Time Synchronization:** Precision Time Protocol (IEEE 1588 / IEEE 802.1AS) or cellular OFDM symbol alignment provides the network-wide clock required for bounded delivery.
- **Multi-Domain Diversity:** Combining spatial replication/elimination (PREOF / 802.1CB), time diversity (ARQ / scheduled retries), and frequency hopping defeats multipath fading and co-channel interference.

## 3. Technology Survey Comparison (Sections 4--7)

| Technology                         | Standards & Spectrum                                                                        | Deterministic Scheduling & Sync                                                                                       | Key RAW / TSN Enablers                                                                                                                | Typical Profile                                                                           |
| ---------------------------------- | ------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| **IEEE 802.11 (Wi-Fi 6/7/mmWave)** | 802.11ax (2021), 802.11be (2024), 802.11ad/ay (60 GHz); 2.4/5/6/60 GHz                      | AP trigger-based OFDMA (RUs of 26..996 subcarriers), MU-EDCA, TWT, 802.1AS FTM time sync                              | 802.1Qbv/802.1CB over MAC SAP, 802.1Qcc managed mode, 802.11be Multi-Link Operation (MLO) frame duplication, 320 MHz                  | Sub-1 ms latency in controlled/managed BSS; high throughput (30+ Gbps EHT)                |
| **IEEE 802.15.4 TSCH (6TiSCH)**    | 802.15.4-2015, RFC 9030, RFC 8480 (6P), RFC 9033 (MSF); 2.4 GHz / sub-GHz ISM               | 10--15 ms timeSlots, 5-byte ASN (>300 yr wrap), CDU matrix, pseudorandom `macHopSeq`, PCE slotframes                  | GMPLS-like Track Forwarding (`0xFFFF` broadcast MAC), PREOF over DODAG Tracks, opportunistic TX-cell reuse & DSCP re-Tracking         | 50--250 kbps, 127-byte frames; industrial process control (Class 2/4), ultra-low power    |
| **3GPP 5G NR**                     | Rel-15/16/17/18 (`TS 23.501`, `TS 38.300`, `TR 23.700-46`); licensed, NPN, NR-U             | gNB centralized scheduling, mini-slots, URLLC preemption of eMBB, DL SPS, UL Configured Grant, ~1 us reference clock  | Rel-16 Virtual TSN Bridge per UPF (DS-TT/NW-TT), Rel-17 TSC node, Rel-18 TSCTSF DetNet router exposure, Dual-UE / Dual-PDU redundancy | <1 ms latency at 10^-5 BLER (0.23/0.24 ms PHY), 99.999% reliability, full mobility (DAPS) |
| **LDACS**                          | ICAO Annex 10 Vol. III SARPs, SESAR2020, RFC 9372; L-band (in-lay between DME, 500 kHz FDD) | Ground Station (GS) centralized scheduler, 240 ms Super-Frame (2000 OFDM symbols: 6.72 ms BCCH/RACH + 4x 58.32 ms MF) | On-demand (DCCH/CCCH) and permanent resource grants, FCI multi-link diversity, integrated CNS (comms + DME-like APNT + surveillance)  | 315--1428 kbps FL / 294--1390 kbps RL, up to 512 aircraft/cell, safety-of-flight ATM      |

## 4. Security and IANA Considerations (Sections 8--9)

- **Security:** Layer 2 authentication and encryption are governed by each underlying standard (WPA2/WPA3, 802.15.4/CoJP, 3GPP mutual authentication, LDACS CNS cybersecurity) alongside referenced IETF specifications.
- **IANA Considerations:** None (Section 8).

## 5. Implementation Checklist for `developing-today/code`

1. Map RAW LL API adapters to technology-specific primitives: 802.11be MLO/OFDMA, 6TiSCH CDU slotframes/Track Forwarding, 5G TSCTSF/QoS flows, and LDACS permanent/on-demand grants.
2. Account for technology-specific latency/MTU envelopes (127-byte TSCH frames and 10--15 ms slots vs. sub-ms 5G/Wi-Fi vs. 60 ms LDACS DCCH spacing) when computing recovery graphs.
3. Support external Redundancy Handling Functions (RHF) implementing DetNet PREOF or IEEE 802.1CB FRER across dual-link/dual-technology access (e.g., Wi-Fi + 5G or Dual-UE 5G).
