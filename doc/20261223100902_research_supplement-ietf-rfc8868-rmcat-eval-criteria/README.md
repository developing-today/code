# IETF RFC 8868: Evaluating Congestion Control for Interactive Real-Time Media

- Story: `developing-today/code#21513` (Track C, cells `C784-C786`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 8868, "Evaluating Congestion Control for Interactive Real-Time Media", January 2021 (`https://datatracker.ietf.org/doc/html/rfc8868`)
- Supporting Reference: IETF RFC 8867 (Evaluation Test Cases)

## 1. Purpose

While RFC 8867 specifies _which_ network scenarios to run, RFC 8868 specifies _how_ to measure and compare candidate congestion control algorithms for interactive real-time media. It defines a uniform set of quantitative metrics, logging requirements, and qualitative design guidelines so algorithms can be evaluated apples-to-apples across simulators (ns-2/ns-3) and real testbeds.

## 2. Core Evaluation Metrics

RFC 8868 requires reporting both **time-series plots** and **summary statistics** (mean, median, 5th/95th/99th percentiles) for every test run:

| Metric                                   | Definition                                                                 | Target Behavior                                                                     |
| ---------------------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Sending Rate**                         | Bits/sec emitted by the media sender (including RTP/UDP/IP headers)        | Smoothly tracks available capacity without sawtooth oscillation                     |
| **Goodput / Receiving Rate**             | Useful media bits/sec delivered to the receiver application                | High link utilization without self-inflicted congestion                             |
| **Packet Loss Rate**                     | Fraction of packets lost in transit (and burst loss length)                | Near-zero in steady state; short bursts during capacity drops                       |
| **End-to-End / Queueing Delay**          | One-way packet delay minus baseline propagation delay                      | Tightly bounded (e.g., < 50-100 ms queueing delay at 95th percentile)               |
| **Convergence Time**                     | Time for a flow to reach steady fair share after startup or capacity shift | Fast ramp-up without triggering persistent queue buildup                            |
| **Bandwidth Utilization & Stability**    | Ratio of aggregate throughput to bottleneck capacity + rate variance       | High utilization with low bitrate oscillation (avoids jarring video quality shifts) |
| **Self-Inflicted Starvation / Fairness** | Share ratio vs. competing RMCAT and TCP flows                              | Avoids starving background TCP _and_ avoids being starved by CUBIC/NewReno          |

## 3. Guidelines for Realistic Evaluation

1. **Avoid Idealized CBR-Only Sources**: Real video encoders cannot instantaneously hit an arbitrary bitrate; evaluations must test with realistic encoder rate-adaptation lag, frame-size jitter, and periodic keyframes.
2. **Test Across Queue Disciplines**: Evaluate against both shallow/deep **DropTail** queues (exposing bufferbloat) and **AQM** queues (CoDel, PIE, ECN-capable routers).
3. **Report Tail Latency, Not Just Means**: Mean delay hides transient `500 ms+` queue excursions that ruin interactive conversation; 95th and 99th percentile queueing delay are mandatory.
4. **Feedback Overhead Accounting**: Include RTCP transport-wide feedback (TWCC / RFC 8888) bandwidth consumption in total link utilization budgets, especially on asymmetric uplink/downlink paths.

## 4. Relevance to `developing-today/code`

RFC 8868's metric suite (95th/99th percentile queueing delay, burst loss length, rate-oscillation stability, and feedback overhead) serves as a disciplined KPI checklist for benchmarking any low-latency streaming or telemetry transport in `developing-today/code`.
