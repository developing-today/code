# RFC 10084: Quality of Outcome (QoO)

- **Document:** RFC 10084 (Informational, November 2026)
- **Authors:** B. I. Teigen Monclair, M. Olden, I. Kunze (Ed.)
- **Working Group / Area:** IPPM (IP Performance Measurement) / Operations and Management Area (OPS)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10084/
- **DOI:** https://doi.org/10.17487/RFC10084
- **Related Specifications:** Broadband Forum TR-452.1 (Quality Attenuation), RFC 6049 (Spatial Composition), RFC 6390, RFC 7679, RFC 7680, RFC 7799, RFC 8762 (STAMP), RFC 9318, RFC 10069 (Multipath QUIC)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Motivation

RFC 10084 introduces the **Quality of Outcome (QoO)** network quality score and framework. Conceptually grounded in **Quality Attenuation** (Broadband Forum TR-452.1), QoO bridges raw objective QoS telemetry and user-perceived application outcomes by translating measured **latency distributions**, **mean packet loss ratios**, and **available throughput** into a 0% to 100% score anchored to two application-specific thresholds:

- **ROP (Requirements for Optimal Performance):** Conditions at which further network improvements yield no perceptible application benefit (`100%`).
- **CPUP (Conditions at the Point of Unacceptable Performance):** Conditions below which application experience becomes unacceptable (`0%`).

## 2. Measurement and Requirement Specification Rules (Sections 3.1 and 3.2)

### 2.1 Measurements and Required Metadata

- QoO is methodology-agnostic (supports active probing such as TWAMP Light, STAMP, IRTT; passive TCP/QUIC handshake/spin-bit monitoring; and on-path telemetry such as IOAM/AltMark).
- When full latency distributions are impractical, RFC 10084 recommends reporting the 10-point BITAG percentile set: `[0th, 10th, 25th, 50th, 75th, 90th, 95th, 99th, 99.9th, 100th]` (trading spatial composability for deployment simplicity).
- Every measurement result **must** carry four metadata groups for reproducibility and precision assessment: (1) method description (standard name, Active/Passive/Hybrid class per RFC 7799, protocol layer), (2) configuration (probe size, traffic class, cyclic/burst/passive sampling pattern), (3) measured path (endpoints, segments, measurement points, direction), and (4) duration (first-sample timestamp, total duration in ms, sample count).

### 2.2 Network Performance Requirement Specifications

- Latency requirements are sets of non-negative `(percentile, latency)` tuples for both ROP and CPUP; **the exact same set of latency percentiles must appear in both ROP and CPUP** and must match the percentiles reported by measurements.
- Packet loss requirements specify a single mean packet loss ratio for ROP and CPUP.
- Throughput specifies a single global minimum threshold (`R_Throughput`).
- Directionality (one-way source-to-destination, one-way destination-to-source, or two-way) **must** be stated and must match the measurement directionality.

## 3. QoO Score Calculation (Section 3.3)

The overall QoO score is the worst (minimum) across the three dimensions:

```text
QoO = min(QoO_latency, QoO_loss, QoO_throughput)
```

1. **Latency Component (`QoO_latency`):** For every percentile `i` in `latency_percentiles`:
   - `m[i] = 1 - ((ML[i] - ROP[i]) / (CPUP[i] - ROP[i]))`
   - `metrics[i] = clamp(0, m[i], 1)`
   - `QoO_latency = min(metrics) * 100`
2. **Packet Loss Component (`QoO_loss`):**
   - `m = 1 - ((M_Loss - ROP_Loss) / (CPUP_Loss - ROP_Loss))`
   - `QoO_loss = clamp(0, m, 1) * 100`
3. **Throughput Component (`QoO_throughput`, binary):**
   - `QoO_throughput = 100` if `M_Throughput >= R_Throughput`, else `0` (forcing overall `QoO = 0`).

### 3.1 Worked Reference Example (Section 3.4)

- Requirements: `R_Throughput = 4 Mbps`; ROP = `{99%: 200 ms, 99.9%: 300 ms, loss: 1%}`; CPUP = `{99%: 500 ms, 99.9%: 600 ms, loss: 5%}`.
- Measured: `99% = 350 ms`, `99.9% = 375 ms`, `loss = 2%`, `throughput = 28 Mbps`.
- Result: `QoO_latency = min(0.5, 0.75) * 100 = 50`, `QoO_loss = 75`, `QoO_throughput = 100`, overall `QoO = 50%`.

## 4. Operational Trade-offs and Known Limitations (Sections 4 and 5)

- **Spatial Composability:** Full convolution-based composition/decomposition across network segments (RFC 6049 / TR-452.1) requires retaining full underlying Quality Attenuation distributions; scalar percentile summaries break composability.
- **Sampling Accuracy (Section 4.8):** Slow sampling rates (`< 1 Hz`) or short windows miss rare latency spikes (overly optimistic scores), whereas timing noise on the scale of ROP/CPUP inflates high percentiles (overly pessimistic scores).
- **Known Limitations (Section 5):** Volatile radio links (4G/5G), loss of temporal burst ordering within static distributions, subsampling uncertainty, non-linearity of interactive QoE (ITU-T G.1051), binary throughput simplification, and arbitrary percentile selection.

## 5. Security, Privacy, and IANA Considerations (Sections 6 to 8)

- **Security:** Authenticate measurement agents, protect telemetry in transit (TLS/DTLS) with optional digital signatures, rate-limit active probes to prevent DoS/self-congestion, and independently validate ROP/CPUP profiles against gaming.
- **Privacy:** Require user consent, minimize collected metadata, anonymize/pseudonymize PII, and disclose collection practices.
- **IANA:** No IANA actions.

## 6. Conformance and Implementation Checklist

1. Enforce identical percentile sets across ROP, CPUP, and measurement outputs, plus matching path directionality.
2. Compute `QoO = min(QoO_latency, QoO_loss, QoO_throughput)` with `[0, 1]` clamping and binary throughput gating.
3. Attach all four mandatory measurement metadata groups (method, configuration, path, duration) to every reported QoO score.
