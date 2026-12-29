# Research Supplement: RFC 2883 -- TCP Duplicate-SACK (D-SACK) Extension

- **Track / Cells**: Track B (`B607-B609`)
- **Batch**: `21513-b457` (`offset-producer-seat`)
- **Primary Source**: S. Floyd, J. Mahdavi, M. Mathis, & M. Podolsky, "An Extension to the Selective Acknowledgement (SACK) Option for TCP", IETF RFC 2883 (Standards Track), July 2000 ([RFC Editor](https://www.rfc-editor.org/info/rfc2883/))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Wire-Format Compatibility

RFC 2883 extends the TCP Selective Acknowledgement (SACK) option defined in RFC 2018 so a TCP data receiver can report the exact sequence range of **duplicate** segments it receives. D-SACK requires no new TCP option kind and no additional negotiation beyond standard SACK-Permitted: it reuses the **first SACK block** in an outgoing ACK to identify the duplicate sequence numbers that triggered the ACK.

## 2. Encoding Rules for Full and Partial Duplicates

- **Full duplicate below cumulative ACK**:
  - When a received segment's sequence numbers are entirely below the cumulative acknowledgement point, the first SACK block (the D-SACK block) reports the duplicate segment's sequence range (e.g., cumulative ACK `4000`, D-SACK block `3000-3500`).
- **Duplicate within an already-SACKed above-cumulative range**:
  - When a duplicate segment falls within a previously received non-contiguous block above the cumulative ACK, the first SACK block reports the duplicate segment and the second SACK block reports the larger contiguous non-contiguous block containing it.
- **Partial duplicate subsegments**:
  - When an incoming segment contains both already-received bytes and new bytes (for example after MTU/segment-size changes), the first D-SACK block reports only the first duplicate subsegment.
- **PAWS interaction**:
  - D-SACK reporting operates independently of Protection Against Wrapped Sequence numbers (PAWS) at the receiver.

## 3. Sender Inference and Congestion-Window Undo

Accurate duplicate reporting lets a TCP sender diagnose _why_ duplicate packets arrived and distinguish four operational causes (RFC 2883 Section 5):

1. **Network packet replication**: Duplicate arrival when the sender never retransmitted that sequence range.
2. **False Fast Retransmit due to packet reordering**: Reordering beyond the 3-duplicate-ACK threshold triggered an unnecessary Fast Retransmit.
3. **Retransmission Timeout (RTO) due to ACK loss**: Data arrived at the receiver, but reverse-path ACKs were lost, causing a timeout retransmit.
4. **Early Retransmission Timeout**: Sudden RTT inflation caused a premature RTO before the original segment's ACK returned.

When D-SACK confirms that a retransmission was spurious, the sender can **undo** the unnecessary congestion-window (`cwnd`) reduction and adapt its reordering threshold, improving throughput without weakening TCP's security properties.

## 4. Verification Checklist for Integrator Review

- Verify that `https://www.rfc-editor.org/info/rfc2883/` resolves to RFC 2883 (Floyd et al., July 2000, Standards Track).
- Confirm the first-block D-SACK encoding rules (Sections 4.1-4.3) and the four duplicate-detection scenarios plus `cwnd`-undo semantics (Section 5).
