# Research Supplement: RFC 5681 -- TCP Congestion Control

- **Batch / Seat**: `21513-b453` (`offset-producer-seat`)
- **Cells**: `B601-B603` (Track B -- Transport & Network RFCs)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 5681: TCP Congestion Control](https://www.rfc-editor.org/info/rfc5681/) (M. Allman, V. Paxson, E. Blanton, September 2009, Standards Track, obsoletes RFC 2581)

## 1. Core State Variables & Four Intertwined Algorithms

RFC 5681 standardizes TCP's four intertwined congestion control algorithms using per-connection state variables `cwnd` (congestion window), `ssthresh` (slow-start threshold), `SMSS` (Sender Maximum Segment Size), and `FlightSize` (outstanding unacknowledged data):

1. **Slow Start (`cwnd < ssthresh`)**:
   - Exponentially ramps transmission rate by incrementing `cwnd` on incoming acknowledgments of new data, establishing the ACK clock.
2. **Congestion Avoidance (`cwnd > ssthresh`)**:
   - Linearly probes available capacity; `cwnd` MUST NOT grow by more than `SMSS` bytes per round-trip time (RTT) once `cwnd` bytes have been acknowledged.
3. **Fast Retransmit**:
   - Triggered upon receiving three duplicate ACKs; retransmits the missing segment (`SND.UNA`) without waiting for the retransmission timeout (RTO).
4. **Fast Recovery**:
   - Inflates `cwnd` to `ssthresh + 3 * SMSS` upon fast retransmit, increments `cwnd` by `SMSS` for each additional duplicate ACK, transmits up to `1 * SMSS` of previously unsent data when windows permit, and deflates `cwnd` back to `ssthresh` once new data is acknowledged.

## 2. Operational & Security Considerations

- **Restarting Idle Connections**: If a TCP sender has not transmitted for more than one RTO, it SHOULD reduce `cwnd` to no more than the restart window (`RW`) and use slow start to re-establish the ACK clock.
- **ACK Division Defense**: Section 5 highlights ACK-division attacks (where a receiver sends many tiny ACKs to inflate `cwnd` artificially) and recommends byte counting (Appropriate Byte Counting) rather than naive per-ACK increments.

## 3. Engineering Takeaways for `developing-today/code`

- Use **byte-counted rate/window accounting** rather than raw packet/event counts when controlling backpressure or sync batch sizes to prevent misbehaving peers from inflating throughput ceilings.
- Reset burst windows conservatively after long idle gaps to avoid synchronized queue spikes on reconnect or resume.
