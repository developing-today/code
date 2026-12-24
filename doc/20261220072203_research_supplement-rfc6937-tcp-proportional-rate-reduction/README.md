# Research Supplement: RFC 6937 -- Proportional Rate Reduction (PRR) for TCP

- **Batch / Track**: `21513-b448` / Track B (`B595-B597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - M. Mathis, N. Dukkipati, Y. Cheng, _Proportional Rate Reduction for TCP_, RFC 6937 (Experimental, May 2013), DOI `https://doi.org/10.17487/RFC6937`, `https://www.rfc-editor.org/info/rfc6937/`
  - Standards Track successor: _Proportional Rate Reduction (PRR)_, RFC 9937 (obsoletes RFC 6937), `https://www.rfc-editor.org/info/rfc9937/`

## 1. Purpose and Scope

Proportional Rate Reduction (PRR) regulates how much data a TCP (or other transport) sender transmits during fast recovery so that the actual flight size smoothly converges toward the congestion control algorithm's target `ssthresh` by the end of recovery.

- **Separation of Concerns**: PRR computes `sndcnt` -- the number of bytes to transmit in response to each arriving ACK -- while leaving the decision of _which_ data to send (retransmitting lost segments vs. transmitting new data) to the loss-detection and scoreboard logic (such as RFC 6675 SACK-based recovery).
- **Compatibility**: Applicable to both Reno (RFC 5681) and CUBIC (RFC 9438); most accurate with SACK (RFC 2018) but does not strictly require SACK.

## 2. Core Algorithms: PRR, PRR-CRB, and PRR-SSRB

At the start of fast recovery, PRR initializes recovery state (`prr_delivered`, `prr_out`, `RecoverFS`, `ssthresh`) and tracks `DeliveredData` (bytes newly indicated as delivered by each ACK) and `inflight` (unacknowledged bytes in flight).

- **Normal Recovery (`inflight > ssthresh`)**: Scales transmissions proportionally to delivered data so flight size decreases smoothly across the recovery RTT rather than stalling or bursting.
- **Severe Loss / Below `ssthresh` (`inflight <= ssthresh`)**:
  - **PRR-CRB (Conservative Reduction Bound)**: Enforces strict packet conservation during recovery; measurements in RFC 6937 showed strict conservation (like Rate-Halving) experienced ~5% more timeouts and smaller final `cwnd` values under heavy burst losses.
  - **PRR-SSRB (Slow Start Reduction Bound)**: Allows sending up to one additional MSS per ACK (bounded by `ssthresh`) when heavy losses push `inflight` far below `ssthresh`, accelerating recovery without sacrificing ACK clocking.

## 3. Properties, Security, and Standards Evolution

- **ACK Clocking**: PRR preserves smooth ACK clocking across recovery events, including burst losses, whereas RFC 6675 can emit large unclocked bursts after burst losses.
- **Byte Accounting & ACK Splitting**: PRR does not change TCP's baseline security profile, though implementations that switch from byte counting to segment counting must guard against ACK-splitting attacks where a receiver acknowledges partial segments to inflate sender congestion accounting.
- **Standards Track Status**: Following extensive Internet deployment (first widely deployed in 2011), the IETF TCPM working group promoted PRR to Standards Track in **RFC 9937**, obsoleting Experimental RFC 6937.
