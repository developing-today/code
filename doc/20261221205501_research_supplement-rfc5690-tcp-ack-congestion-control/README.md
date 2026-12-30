# Research Supplement: RFC 5690 -- Adding Acknowledgement Congestion Control to TCP

- **Batch / Cell**: `21513-b507` / Track B (`B673-B675`)
- **Primary Reference**: RFC 5690 -- Adding Acknowledgement Congestion Control to TCP, S. Floyd, A. Arcia, D. Ros, J. Iyengar, February 2010 (`https://datatracker.ietf.org/doc/html/rfc5690`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem Statement: Reverse-Path ACK Congestion

Standard TCP applies congestion control only to data segments, not to pure acknowledgement (ACK) packets. On **bandwidth-asymmetric links** (such as ADSL, cable, satellite, or shared-medium wireless networks where upstream capacity is a small fraction of downstream capacity), sending one ACK for every two data segments (standard delayed ACK, `R = 2`) can saturate the reverse link, causing ACK drops, bursty forward transmissions, and starvation of competing reverse-path flows.

## 2. ACK Ratio (`R`) and Control Loop

RFC 5690 adapts the ACK Congestion Control (ACKCC) mechanism originally specified for DCCP CCID 2 (RFC 4341) to TCP:

- **ACK Ratio (`R`)**: The data receiver sends at least one ACK for every `R` full-sized data segments received (default `R = 2` for delayed ACKs).
- **Increasing `R` on reverse-path congestion**: When the data sender detects lost or ECN-marked pure ACK packets on the reverse path, it instructs the data receiver to **increase `R`** (multiplicatively, up to a safe bound `R_max`, e.g., `cwnd / 2` so at least two ACKs per RTT arrive to keep the ACK clock alive).
- **Decreasing `R` when congestion clears**: During congestion-free RTTs on the reverse path, the sender gradually reduces `R` linearly back toward `2` (or `1`), restoring fine-grained ACK clocking.

## 3. Interaction with TCP Data Sender Mechanisms

- **Appropriate Byte Counting (ABC, RFC 3465)**: With `R > 2`, each ACK acknowledges more bytes than usual. Byte-based congestion window growth (with burst limits) prevents ACKCC from artificially slowing `cwnd` growth compared to standard packet-counting TCP.
- **Micro-burst mitigation**: A large `R` causes each arriving ACK to open `cwnd` by `R` segments at once; senders should apply **pacing** or `MaxBurst` limits to avoid inducing forward-path queue drops.
- **Loss recovery**: Duplicate ACKs for out-of-order segments are still sent immediately (unthrottled by `R`) so Fast Retransmit and SACK loss recovery are not delayed.

## 4. Historical Context and Practical Relevance

- RFC 5690 is an Informational design analysis rather than a wire-format Standards Track RFC; it influenced later transport designs including **QUIC** (RFC 9000 + `ACK_FREQUENCY` frame draft), where receivers dynamically adjust ACK decimation thresholds under sender control.
