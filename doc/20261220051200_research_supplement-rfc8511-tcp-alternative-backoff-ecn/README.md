# Research Supplement: IETF RFC 8511 -- TCP Alternative Backoff with ECN (ABE)

- **Batch**: `21513-b428` (`code-producer-seat`)
- **Track / Cells**: Track B (`B568-B570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - RFC 8511 (N. Khademi, M. Welzl, G. Armitage, G. Fairhurst, December 2018, Experimental, TCPM WG, DOI: `10.17487/RFC8511`): https://www.rfc-editor.org/info/rfc8511/

## 1. Motivation: Classic ECN vs. Modern Delay-Targeting AQM

Under RFC 3168 ("Classic ECN"), a TCP sender responds to an ECN Congestion Experienced (CE) mark identically to a packet drop (e.g., halving `cwnd` in NewReno or multiplying by `0.7` in CUBIC). However, modern Active Queue Management (AQM) algorithms such as CoDel (RFC 8289) and PIE (RFC 8033) mark packets early to maintain a low queuing-delay target rather than waiting for bottleneck buffer exhaustion. Applying a full loss-sized backoff to an early AQM mark can underutilize the bottleneck link when queues are intentionally shallow.

## 2. ABE Mechanism (Sender-Side Only)

RFC 8511 defines **Alternative Backoff with ECN (ABE)** as a purely **sender-side** Experimental modification to TCP congestion avoidance that decouples the multiplicative decrease factor for ECN-signaled congestion (`beta_{ecn}`) from the factor for inferred packet loss (`beta_{loss}`):

| Congestion Control Algorithm | Standard `beta_{loss}` | Recommended ABE `beta_{ecn}` |
| ---------------------------- | ---------------------- | ---------------------------- |
| TCP NewReno                  | `0.5`                  | `0.7` to `0.85`              |
| TCP CUBIC (RFC 8312)         | `0.7`                  | `0.85`                       |

Key behavioral invariants:

- **No Wire Changes**: ABE requires no changes to TCP headers, receiver behavior, or network routers, and has no IANA actions.
- **Loss Path Unchanged**: ABE applies _only_ when congestion is signaled via ECN-marked packets. Whenever packets are lost (including on non-ECN bottlenecks), the sender falls back to its standard `beta_{loss}` response, preventing congestion collapse.
- **Floor Guidance**: Senders continue to observe RFC 3168 Section 6.1.2 guidance when `cwnd` is below `2 * SMSS`.

## 3. Deployment Experience and Safety Considerations

- **Implementation Precedent**: Reference ABE support was committed to the mainline FreeBSD kernel on March 19, 2018.
- **Coexistence / Fairness**: Because ABE backs off less aggressively on ECN marks than non-ABE Classic ECN flows, fairness depends on AQM deployment, RTT differences, and competing congestion controls (e.g., CUBIC). RFC 8511 is published as Experimental to evaluate these interactions under real Internet conditions.

## 4. Verification Checklist (Integrator)

- Confirm the RFC Editor URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
