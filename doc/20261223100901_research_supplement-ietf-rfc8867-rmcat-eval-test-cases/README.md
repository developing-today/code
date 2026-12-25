# IETF RFC 8867: Test Cases for Evaluating Congestion Control for Interactive Real-Time Media

- Story: `developing-today/code#21513` (Track B, cells `B784-B786`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 8867, "Test Cases for Evaluating Congestion Control for Interactive Real-Time Media", January 2021 (`https://datatracker.ietf.org/doc/html/rfc8867`)
- Supporting Reference: IETF RFC 8868 (Evaluation Criteria), IETF RFC 8869 (Wireless Test Cases)

## 1. Purpose

Interactive real-time media (WebRTC audio/video) differs sharply from bulk TCP transfers: bitrates are bounded by encoder min/max ranges, frames arrive in periodic bursts, and **low one-way queueing delay** matters as much as throughput. RFC 8867 defines a reproducible suite of network simulation and testbed scenarios used by the IETF RMCAT (RTP Media Congestion Avoidance Techniques) working group to benchmark candidate congestion controllers (GCC, NADA, SCReAM).

## 2. Baseline Dumbbell Topology and Media Model

Most basic test cases use a **single-bottleneck dumbbell topology**:

- Bottleneck queue size: typically `300 ms` (or varied across `20 ms`, `300 ms`, `1000 ms` for bufferbloat sensitivity) with DropTail or AQM (PIE / CoDel).
- One-way propagation delay: `50 ms` baseline (RTT `100 ms`), with variants up to `150 ms` one-way (`300 ms` RTT) for intercontinental paths.
- Synthetic media source: video encoder model with configurable target bitrate, frame rate (e.g., `30 fps`), ramp-up/ramp-down lag, and occasional I-frame bursts.

## 3. Core Test Case Matrix (RFC 8867 Section 5)

| Test Case                                          | Scenario                                                                          | Primary Stress Signal                                                |
| -------------------------------------------------- | --------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `5.1` Variable Available Capacity (Single Flow)    | Stepwise capacity drops and recoveries (e.g., `1 -> 2.5 -> 0.6 -> 1 Mbps`)        | Ramp-up responsiveness without overshoot or sustained queueing delay |
| `5.2` Variable Available Capacity (Multiple Flows) | Two concurrent RMCAT flows sharing a shifting bottleneck                          | Intra-protocol fairness and convergence speed                        |
| `5.3` Congested Feedback Link                      | Bottleneck congestion on _both_ forward media path and reverse RTCP feedback path | Resilience to delayed or dropped RTCP feedback packets               |
| `5.4` Competing Media Flows (Same CC)              | Staggered start/stop of 3 RMCAT flows                                             | Fair bandwidth share convergence when flows enter/leave              |
| `5.5` Round-Trip Time Fairness                     | Competing RMCAT flows with distinct RTTs (`10 ms` vs. `100 ms` vs. `300 ms`)      | Preventing short-RTT flows from starving long-RTT peers              |
| `5.6` Media Flow Competing with Long TCP           | RMCAT flow sharing bottleneck with a long-lived greedy TCP (NewReno/CUBIC) flow   | Avoiding starvation under loss-based TCP buffer-filling              |
| `5.7` Media Flow Competing with Short TCP Flows    | Periodic bursts of short HTTP/web TCP transfers                                   | Absorbing transient queue spikes without bitrate collapse            |
| `5.8` Media Pause and Resume                       | One of two competing flows pauses transmission then resumes                       | Releasing unused capacity quickly and reclaiming fair share cleanly  |

## 4. Relevance to `developing-today/code`

When validating real-time streaming or WebRTC transport stacks in `developing-today/code`, RFC 8867's scenario matrix provides ready-made regression tests (especially `5.1` step capacity changes, `5.3` congested reverse feedback, and `5.6`/`5.7` TCP coexistence) that catch bufferbloat and bitrate-collapse bugs missed by static-bandwidth smoke tests.
