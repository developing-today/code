# IETF RFC 8869: Evaluation Test Cases for Interactive Real-Time Media over Wireless Networks

- Story: `developing-today/code#21513` (Track B, cells `B787-B789`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 8869, "Evaluation Test Cases for Interactive Real-Time Media over Wireless Networks", January 2021 (`https://datatracker.ietf.org/doc/html/rfc8869`)
- Supporting References: IETF RFC 8867 (Wired RMCAT Test Cases), IETF RFC 8868 (RMCAT Evaluation Criteria)

## 1. Why Wired Test Cases Are Insufficient

Wired dumbbell benchmarks (RFC 8867) assume deterministic link capacities and clean queue-overflow losses. Wireless access links (LTE/5G cellular and IEEE 802.11 Wi-Fi) violate those assumptions in ways that break naive delay-based or loss-based congestion controllers:

- **Link-Layer Retransmissions (HARQ / RLC-AM / 802.11 MAC retries)**: Radio losses are hidden from IP/UDP by link-layer ARQ, turning random radio noise into sudden **delay spikes** (50-300 ms) followed by packet bursts.
- **Shared-Medium Contention (Wi-Fi CSMA/CA)**: Uplink and downlink flows share the same airtime; increasing packet rate (even with small packets) increases collision probability and channel-access backoff.
- **Rapid Capacity Swings & Mobility**: User movement, fading, and cell handovers can halve or double effective radio throughput within hundreds of milliseconds.

## 2. Cellular (LTE) Test Case Suite

RFC 8869 defines cellular scenarios using 3GPP Urban Macro / Pedestrian / Vehicular channel models with proportional-fair (PF) base-station scheduling:

1. **Single & Multiple RMCAT Flows Over Shared Cell**: Evaluates whether delay-based controllers distinguish PF-scheduler per-user resource shifts from persistent congestion.
2. **Competing Background Traffic (FTP / HTTP / TCP)**: Measures resilience when background TCP flows fill per-bearer RLC buffers (bufferbloat at the eNodeB / gNodeB).
3. **Mobility and Handover**: Simulates radio fade and handover outages (brief blackouts of 50-200 ms), testing rapid recovery without falsely collapsing to minimum video bitrate for tens of seconds.

## 3. Wi-Fi (IEEE 802.11) Test Case Suite

Wi-Fi scenarios model an Access Point (AP) serving multiple stations (STAs) under DCF / EDCA:

| Scenario                                 | Stress Mechanism                                                | Target CC Behavior                                                      |
| ---------------------------------------- | --------------------------------------------------------------- | ----------------------------------------------------------------------- |
| **Multiple STAs / Competing Media**      | Contention-window backoff and airtime sharing across stations   | Converge fairly without driving AP TX queue into oscillation            |
| **Media + Greedy TCP Uploads/Downloads** | AP buffer filling + TCP ACK contention on shared medium         | Keep 95th-percentile queueing delay bounded despite TCP bursts          |
| **Hidden Terminals / Varying PHY Rate**  | Sudden MCS (Modulation and Coding Scheme) rate-adaptation drops | React swiftly to reduced airtime capacity without prolonged packet loss |

## 4. Relevance to `developing-today/code`

Any real-time media or low-latency remote-control transport tested in `developing-today/code` should include wireless-specific stress profiles (especially link-layer ARQ delay spikes + bursts and brief handover blackouts) so congestion controllers do not overreact to transient radio jitter.
