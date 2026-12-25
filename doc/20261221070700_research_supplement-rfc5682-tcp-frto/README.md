# Research Supplement: IETF RFC 5682 -- TCP Forward RTO-Recovery (F-RTO)

- **Track / Slice**: Track B (`B637-B639`)
- **Batch**: `21513-b480` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: P. Sarolahti, M. Kojo, K. Yamamoto, and M. Hata, _Forward RTO-Recovery (F-RTO): An Algorithm for Detecting Spurious Retransmission Timeouts with TCP_, IETF RFC 5682, Standards Track, September 2009 (updates experimental RFC 4138), `https://www.rfc-editor.org/info/rfc5682/`

## 1. Problem: Spurious Retransmission Timeouts

A sudden network delay spike (such as wireless link handoff or queuing burst) can cause a TCP sender's Retransmission Timeout (RTO) to fire even though the original segments were delayed rather than lost. Without detection, conventional TCP enters slow start and unnecessarily retransmits the entire flight of already-delivered segments. F-RTO is a **sender-only** algorithm (requiring no TCP option or receiver changes) that detects spurious RTOs by probing with new data after the first post-RTO ACK.

## 2. Basic F-RTO State Machine

F-RTO alters TCP sender behavior only immediately following an RTO expiry:

1. **Step 1 (RTO Expiry)**: Retransmit the first unacknowledged segment, set `SpuriousRecovery = FALSE`, and record the highest sequence number transmitted so far in `recover`.
2. **Step 2 (First Post-RTO ACK)**:
   - **Revert to Conventional Recovery**: If the ACK is a duplicate ACK, acknowledges `>= recover`, or does not acknowledge all of the segment retransmitted in Step 1, revert immediately to standard slow-start RTO recovery (`SpuriousRecovery` stays `FALSE`).
   - **Forward Probe**: If the ACK advances the window (`SND.UNA < ack < recover`), transmit **up to two new (previously unsent) segments** (overriding Nagle if needed) and advance to Step 3. If no unsent data is available or the receiver window blocks new transmissions, fall back to conventional RTO recovery (or apply Appendix A window-limited alternatives).
3. **Step 3 (Second Post-RTO ACK)**:
   - Only a duplicate ACK or a new cumulative ACK advancing the window triggers Step 3 (other ACKs are ignored).
   - If the second ACK advances the window (acknowledging original segments transmitted before the timeout that were never retransmitted), the timeout is declared **spurious** (`SpuriousRecovery = TRUE`).
   - If the second ACK is a duplicate ACK, the timeout is treated as genuine loss and the sender begins retransmitting unacknowledged segments.

## 3. SACK-Enhanced F-RTO and RFC 4138 Updates

- **SACK-Enhanced Variant (Section 3)**: Resets the SACK scoreboard upon RTO per RFC 2018; duplicate ACKs arriving before the cumulative ACK for the retransmitted segment update the scoreboard while staying in Step 2; if RTO expires again, restart at Step 1.
- **Changes from RFC 4138 (Appendix B)**: Clarified behavior under multiple consecutive timeouts, specified handling of ACKs that neither advance the window nor qualify as duplicate ACKs, refined the SACK-enhanced description, and removed SCTP considerations to focus purely on TCP.

## 4. Specification-Generation Relevance

1. **Sender-Only Protocol Upgrades**: F-RTO demonstrates how a transport state machine can detect delay-induced false loss purely from ACK arrival order without wire-format negotiation.
2. **Window-Limited Edge Cases**: Explicitly guarding Step 2 on available unsent data and `rwnd` avoids stalls when a connection is application-limited or receiver-window-limited at RTO time.
