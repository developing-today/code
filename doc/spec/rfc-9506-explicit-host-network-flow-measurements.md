# RFC 9506: Explicit Host-to-Network Flow Measurements Techniques

- **RFC**: [RFC 9506](https://www.rfc-editor.org/info/rfc9506/)
- **Title**: Explicit Host-to-Network Flow Measurements Techniques
- **Published**: October 2023
- **Status**: Informational
- **Stream / Working Group**: IETF / IP Performance Measurement (IPPM) Working Group (Operations and Management Area)
- **Authors**: M. Cociglio, A. Ferrieux, G. Fioccola, I. Lubashev, F. Bulgarella, M. Nilo, I. Hamchaoui, R. Sisto
- **DOI**: `10.17487/RFC9506`

## 1. Scope and Motivation

Transport encryption (such as QUIC and TLS over TCP) hides sequence numbers, acknowledgment numbers, and transport timestamps from intermediate network observers. Following the principles of RFC 8558 (explicit path signals) and RFC 7799 (hybrid measurement), RFC 9506 describes protocol-independent, low-overhead marking bits placed in clear transport headers (for example, QUIC short-header reserved bits or UDP options/surplus space) so passive on-path observers can measure round-trip latency and packet loss without decrypting payloads or inspecting transport internals.

## 2. Explicit Latency Measurement Bits

### 2.1 Spin Bit (`S`, 1 bit)

- **Mechanism**: Endpoints toggle a 1-bit `S` value once per round-trip time (RTT), forming a square wave whose period equals `2 * RTT`.
- **Properties**: Simple and continuous, but susceptible to measurement distortion from packet reordering, packet loss near edge transitions, and application-limited pauses between packets.

### 2.2 Delay Bit (`D`, 1 bit)

- **Mechanism**: A single packet marked with `D = 1` (a "delay sample") bounces back and forth between client and server once per RTT, avoiding square-wave edge ambiguity.
- **Client Generation (`ds_time`)**: If no reflected `D = 1` arrives within `T_Max`, the client regenerates a fresh delay sample. `T_Max` may be configured statically (`T_Max_p`, e.g., 1 second) or dynamically (`T_Max_c = 2 * RTT + 100 ms`).
- **Endpoint Reflection Suppression**: To bound endpoint processing error, an endpoint MUST NOT reflect `D = 1` if its internal turnaround delay exceeds a configured threshold (default `1 ms`), bounding total reflection-induced RTT error to at most `2 ms`.
- **Observer Filtering**: Passive observers reject stale samples using an upper-bound threshold `T_Max - K` (for example, `K = 10%` of `T_Max`).
- **Supported Metrics**: End-to-end RTT, Half-RTT (upstream and downstream components relative to the observer), and Intra-domain RTT (via two observers at domain ingress/egress).
- **Combining `S + D`**: Using both bits yields high-precision, low-error samples from `D` while preserving continuous fallback visibility from `S`.

## 3. Explicit Loss Measurement Bits

| Bit | Name                  | Size / Coupling    | Core Algorithm and Formulas                                                                                                                                                                                                                  |
| --- | --------------------- | ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `T` | Round-Trip Loss       | 1 bit (+ `S`)      | 6-RTT cycle: 2-RTT Generation, 1-RTT Pause, 2-RTT Reflection, 1-RTT Pause. Client generation token cap = `1`. Samples `1/3` to `1/(3 * ppa)` of packets.                                                                                     |
| `Q` | sQuare Bit            | 1 bit (standalone) | Alternate-Marking fixed packet block of power-of-2 size `N >= 64` (default `N = 64`). Upstream loss: `uloss = 1 - avg(p) / N`. Uses Marking Block Threshold `X < N / 2`; burst loss `< 2 * N` detected via `3 * N - measured`.               |
| `L` | Loss Event Bit        | 1 bit (standalone) | Sender maintains an Unreported Loss counter incremented per detected lost packet (or fractional TCP segment) and sets `L = 1` while counter > 0. End-to-end loss: `eloss = fraction(L = 1)`. Characterizes loss profiles (random vs. burst). |
| `R` | Reflection Square Bit | 1 bit (+ `Q`)      | Receiver toggles `R` every `M = round(avg(p))` packets using carry `Mr = avg(p) + r_avg; M = round(Mr); r_avg = Mr - M`. Yields total round-trip loss `tqloss = 1 - avg(t) / N`, `eloss_unobserved`, `hrtloss`, and `dloss`.                 |
| `E` | ECN-Echo Event Bit    | 1+ bits            | Mirrors Explicit Congestion Notification (`CE`, or `ECT(0)`/`ECT(1)`/`ECN-CE`) counts back to on-path observers.                                                                                                                             |

### 3.1 Combined `L + Q` Loss Decomposition

Combining the `L` (end-to-end loss) and `Q` (upstream loss before observer) bits allows a single on-path observer to isolate downstream loss (`dloss`) beyond the observation point:

```text
dloss = (eloss - uloss) / (1 - uloss)
```

This combination also detects silent packet drops inside the measurement mirror tap or observer itself whenever observed `Q` counts diverge from endpoint-reported `L` events.

## 4. Protocol Deployment, Ossification, Security, and Privacy

- **Anti-Ossification (GREASE)**: Protocols carrying explicit measurement bits SHOULD apply GREASE-style randomization (RFC 8701) on unused or unnegotiated flows so middleboxes do not ossify on fixed bit values.
- **Optimistic ACK Defense**: When a transport skips packet numbers as an optimistic-ACK defense (as in QUIC), the sender shortens the current `Q` marking block by the number of skipped packet numbers so observers do not misinterpret intentional gaps as packet loss.
- **RTT Obfuscation (Hidden Delay)**: Clients concerned about revealing exact end-to-end RTT or proximity to observers can inject a constant random reflection delay ("Hidden Delay"), preserving relative variance visibility while masking absolute baseline latency.
- **Connection Migration and Linkability**: In protocols like QUIC, endpoints MUST reset explicit measurement counters and state upon Connection ID rotation or IP/port migration to prevent cross-path correlation.
- **IANA Considerations**: RFC 9506 defines protocol-independent techniques and requests no IANA registrations.

## 5. References

- [RFC 9506](https://www.rfc-editor.org/info/rfc9506/): Explicit Host-to-Network Flow Measurements Techniques
- RFC 7799: Active and Passive Metrics and Methods (with Hybrid Types In-Between)
- RFC 8558: Transport Protocol Path Signals
- RFC 8701: Applying Generate Random Extensions And Sustain Extensibility (GREASE) to TLS Extensibility
