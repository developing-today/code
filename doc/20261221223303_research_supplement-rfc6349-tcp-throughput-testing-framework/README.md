# Research Supplement: IETF RFC 6349 -- Framework for TCP Throughput Testing

- **Primary source**: G. Constantine, G. Forget, R. Geib, and R. Schrage, "Framework for TCP Throughput Testing", IETF RFC 6349 (Informational), August 2011.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc6349`
- **Track / Batch**: Track B (`B679-B681`) / `21513-b511`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation: Closing the Gap Between L2/L3 Benchmarks and Application TCP

Classic L2/L3 network acceptance tests (such as RFC 2544) measure stateless UDP frame throughput and loss, which routinely pass even when real user applications suffer severe TCP throughput degradation due to insufficient TCP receive windows, shallow switch buffers, policer microburst drops, or path MTU blackholes. RFC 6349 defines a repeatable, stateful **end-to-end TCP throughput methodology** that connects physical link capacity (`BB`) and baseline round-trip time (`RTT`) directly to achievable TCP goodput.

## 2. Four-Step RFC 6349 Test Methodology

1. **Path MTU Discovery (PMTUD)**: Determine the true end-to-end Path MTU (and resulting TCP MSS) using RFC 4821 / DF-bit probing so fragmentation or ICMP blackholing does not distort results.
2. **Baseline RTT and Bottleneck Bandwidth (`BB`) Measurement**:
   - Measure unloaded **Baseline RTT** (`RTT_base`) with minimal-load probes.
   - Measure **Bottleneck Bandwidth (`BB`)** (L2/L3 committed rate) and compute the **Bandwidth-Delay Product**: `BDP = BB * RTT_base`.
   - Derive the **TCP Receive Window (`RWND`)** required to saturate the pipe (`RWND >= BDP`, enabling RFC 1323/7323 Window Scaling when `BDP > 65535` bytes) and compute the **Ideal TCP Throughput** accounting for L2/IP/TCP header overhead.
3. **Single- and Multi-Connection Stateful TCP Transfer Tests**:
   - Run timed bulk TCP transfers (single stream and parallel streams to emulate realistic aggregate workloads) with properly sized socket buffers (`SO_SNDBUF` / `SO_RCVBUF >= BDP`).
   - Record actual bytes transferred, retransmitted bytes, and loaded RTT samples throughout the transfer.
4. **Metric Calculation and Bottleneck Diagnosis**: Compare observed throughput against Ideal TCP Throughput using the three RFC 6349 metrics below.

## 3. Core RFC 6349 Diagnostic Metrics

- **Transfer Time Ratio (TTR)**:
  `TTR = Actual_TCP_Transfer_Time / Ideal_TCP_Transfer_Time` (equivalently `Ideal_Throughput / Actual_Throughput`). A value of `1.0` indicates full wire-rate TCP utilization; values `> 1.0` quantify the exact slowdown factor.
- **TCP Efficiency Percentage**:
  `TCP_Efficiency = (Transmitted_Bytes - Retransmitted_Bytes) / Transmitted_Bytes * 100%`. Low efficiency directly implicates packet loss, policer drops, or link errors rather than window starvation.
- **Buffer Delay Percentage**:
  `Buffer_Delay = (Average_RTT_During_Transfer - Baseline_RTT) / Baseline_RTT * 100%`. High Buffer Delay paired with high TCP Efficiency indicates **bufferbloat** (excessive queuing delay along the path), whereas low Buffer Delay with low throughput and zero retransmissions points to an under-sized `RWND` or sender-side pacing limit.

## 4. Practical Value for Infrastructure Benchmarking

- **Separating host limits from network limits**: Measuring `BDP`, `TCP Efficiency`, and `Buffer Delay` together prevents misdiagnosing a small kernel `rmem_max` socket buffer as a carrier link defect.
- **Repeatable WAN/VPN acceptance**: Useful as a structured acceptance harness when benchmarking WireGuard/mesh tunnels, homelab uplinks, or inter-region replication paths.
