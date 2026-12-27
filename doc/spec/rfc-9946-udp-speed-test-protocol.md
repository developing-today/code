# RFC 9946: The UDP Speed Test Protocol (UDPSTP) for One-Way IP Capacity Metric Measurement

- **RFC:** 9946
- **Title:** The UDP Speed Test Protocol (UDPSTP) for One-Way IP Capacity Metric Measurement
- **Status:** Proposed Standard (IETF Standards Track)
- **Stream / Area / Working Group:** IETF / Operations and Management Area (OPS) / IPPM WG
- **Published:** April 2026
- **Authors:** A. Morton (AT&T Labs), L. Ciavattone (AT&T Labs), R. Geib, Ed. (Deutsche Telekom)
- **DOI:** `10.17487/RFC9946`
- **Source:** https://www.rfc-editor.org/info/rfc9946/

## 1. Purpose and Measurement Architecture

RFC 9946 specifies the UDP Speed Test Protocol (UDPSTP) over UDP (RFC 768) for measuring One-Way Maximum IP-Layer Capacity as defined in RFC 9097 (and Broadband Forum TR-471). UDPSTP operates a closed-loop receiver-to-sender feedback channel that dynamically drives server-side sending-rate adjustments during client-initiated downstream or upstream capacity tests. It also supports coordinated multi-connection tests using `mcIndex`, `mcCount`, and `mcIdent` fields.

## 2. Protocol Phases and PDU Formats

UDPSTP runs in two phases -- a Control Phase initiated on standard UDP port `24601` (service `udpstp`) before migrating to a server-allocated ephemeral port, followed by a Data Phase (Sections 4, 6-9, 12.3.1):

| Phase   | PDU                 | `pduId`  | Key Fields and Behavior                                                                                                                                                                                                                                                                                                |
| ------- | ------------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Control | Test Setup          | `0xACE1` | `protocolVer` (`20`), `maxBandwidth` (upstream flag `CHSR_USDIR_BIT = 0x8000`), `modifierBitmap` (`0x01` Jumbo >1 Gbps up to 9000 B / <=1 Gbps max 1250 B; `0x02` Traditional 1500 B MTU).                                                                                                                             |
| Control | Null Request        | `0xDEAD` | Sent server -> client from the allocated ephemeral port to open NAT/firewall pinholes.                                                                                                                                                                                                                                 |
| Control | Test Activation     | `0xACE2` | Direction (`1` = upstream, `2` = downstream), `lowThresh`, `upperThresh`, `trialInt`, `testIntTime` (default <=10 s), `subIntPeriod` (default 1000 ms), `dscpEcn` (ECN = `not_ECT`), `srIndexConf`, `rateAdjAlgo` (`0` = Type B / Y.1540 Amd 2; `1` = Type C / TR-471), 28-byte `sendingRate` dual-transmitter struct. |
| Data    | Load PDU            | `0xBEEF` | `lpduSeqNo`, `udpPayload`, `spduSeqErr`, timestamps, `rttRespDelay`.                                                                                                                                                                                                                                                   |
| Data    | Status Feedback PDU | `0xFEED` | `spduSeqNo`, `srStruct`, `subIntSeqNo`, 56-byte `sisSav` sub-interval statistics, trial-interval stats, `clockDeltaMin`, `rttMinimum`, `rttVarSample` (`STATUS_NODEL = UINT32_MAX`).                                                                                                                                   |

- **Graceful stop and watchdogs:** Graceful teardown transitions `TEST_ACT_STOP1` (1, server local) -> `TEST_ACT_STOP2` (2, server -> client, echoed client -> server). Load and Status PDU watchdog timers default to <=1 s, terminating the test after an additional 2 s.

## 3. Congestion Safeguards and Transport Rules

- **Diagnostic-only scope (Sections 4.1-4.2, 5.1):** UDPSTP MUST NOT be used as a general-purpose congestion control algorithm (CCA); it is restricted to diagnostic and operational capacity testing.
- **Operational guardrails:** Limit deployments to 1 concurrent independent test per network path; consumer clients MUST NOT initiate fixed-rate tests.
- **Default congestion thresholds:** 10 sequence gaps, 30 ms lower delay-variation threshold, 90 ms upper delay-variation threshold, and 3 consecutive feedback intervals (maximum 500 ms).
- **MTU handling:** UDPSTP does not run DPLPMTUD; the IPv4 Don't Fragment (DF) bit SHOULD be set.

## 4. Security, Authentication Modes, and Integrity

- **Payload confidentiality (Sections 5.3-5.6):** UDPSTP carries synthetic test payloads and does not encrypt them.
- **Authentication modes:**
  - **Mode 1 (`AUTHMODE_1`, REQUIRED):** 32-byte HMAC-SHA-256 (`authDigest`) plus 32-bit `authUnixTime` (+/- 5 s replay window) on Control Phase PDUs.
  - **Mode 2 (`AUTHMODE_2`, OPTIONAL):** Extends authentication to Status Feedback PDUs.
- **Key Derivation Function (Section 5.4.1):** NIST SP 800-108 Counter Mode with HMAC-SHA-256 PRF (`r = 32`, Label `"UDPSTP"`, Context = UTF-8 `authUnixTime` from the initial Test Setup Request) deriving 512 bits split into a 256-bit Client Authentication Key and a 256-bit Server Authentication Key.
- **Checksums:** The standard UDP checksum MUST be enabled. An optional 16-bit one's complement header `checkSum` covers the UDPSTP header only.

## 5. IANA Considerations

Section 12 registers UDP port `24601` (`udpstp`), the KeyTable KDF identifier `HMAC-SHA-256`, and a new `UDP Speed Test Protocol (UDPSTP)` registry group comprising 9 subregistries.
