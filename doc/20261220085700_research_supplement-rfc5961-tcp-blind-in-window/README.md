# Research Supplement: RFC 5961 -- Improving TCP's Robustness to Blind In-Window Attacks

- **Batch**: `21513-b435` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B577-B579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc5961/ (A. Ramaiah, R. Stewart, M. Dalal; IETF Proposed Standard, August 2010, DOI `10.17487/RFC5961`; updated by RFC 9293)

## 1. Purpose and Scope

RFC 5961 hardens TCP endpoints against off-path ("blind") attackers who guess in-window sequence numbers to tear down long-lived connections (such as BGP sessions) or inject forged payload segments. Under RFC 793, any in-window `RST`, `SYN`, or `DATA` segment with an acceptable sequence/ACK number could reset or corrupt a synchronized connection.

## 2. Three Mitigations and the Challenge ACK Mechanism

1. **Blind Reset Attack Using `RST` (Section 3)**:
   - Outside-window `RST` (`SEG.SEQ < RCV.NXT` or `SEG.SEQ >= RCV.NXT + RCV.WND`): silently drop.
   - Exact match (`SEG.SEQ == RCV.NXT`): immediately abort the connection.
   - In-window but non-exact (`RCV.NXT < SEG.SEQ < RCV.NXT + RCV.WND`): do **not** reset immediately; instead send a **Challenge ACK** so a legitimate peer replies with an exact-sequence `RST` confirming connection termination.
2. **Blind Reset Attack Using `SYN` (Section 4)**:
   - Receiving a `SYN` in a synchronized state triggers a **Challenge ACK** rather than immediately aborting; if the peer truly restarted, it responds with an exact-sequence `RST`, after which the local endpoint terminates and awaits a fresh `SYN`.
3. **Blind Data Injection Attack (Section 5)**:
   - Shrinks the range of acceptable `SEG.ACK` values for incoming segments to `SND.UNA - MAX.SND.WND <= SEG.ACK <= SND.NXT` (older ACKs outside this narrower bound are dropped and answered with a Challenge ACK rather than accepted).

## 3. Operational and Security Notes

- **Challenge ACK Throttling**: RFC 5961 recommends rate-limiting Challenge ACKs to prevent off-path attackers from triggering ACK storms or RST/ACK wars with non-conformant middleboxes.
- **Threat Model Boundary**: RFC 5961 Section 10 explicitly notes that these state-machine checks do **not** defend against on-path attackers who can observe live sequence numbers; cryptographic transport authentication (e.g., TLS, TCP-AO) is required for on-path threats.
- **Standards Integration**: RFC 9293 incorporates RFC 5961's mitigations into the core TCP specification (with Section 5's `SEG.ACK` narrowing retained as an implementation option).

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 5961 URL resolves and verify the three mitigation sections and RFC 9293 update relationship.
