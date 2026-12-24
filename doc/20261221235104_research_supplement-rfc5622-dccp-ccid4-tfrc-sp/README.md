# Research Supplement: IETF RFC 5622 -- Profile for DCCP Congestion Control ID 4 (TFRC-SP)

- **Primary source**: S. Floyd and E. Kohler, "Profile for Datagram Congestion Control Protocol (DCCP) Congestion Control ID 4: TCP-Friendly Rate Control for Small Packets (TFRC-SP)", IETF RFC 5622 (Experimental), August 2009.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc5622`
- **Track / Batch**: Track B (`B682-B684`) / `21513-b513`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Relationship to DCCP, CCID 3, and TFRC-SP (RFC 4828)

The Datagram Congestion Control Protocol (DCCP, RFC 4340) decouples unreliable datagram framing from pluggable congestion control profiles identified by **Congestion Control IDs (CCIDs)**. While **CCID 3** (RFC 4342) implements standard TFRC (RFC 5348) for smooth-rate flows with standard-sized packets, **CCID 4** (RFC 5622) binds DCCP to **TFRC-SP** (RFC 4828) for applications that transmit small packets (such as VoIP or interactive control telemetry) and need roughly the same _byte_ bandwidth as competing 1460-byte TCP flows without violating packet-rate safety bounds.

## 2. Key Specification Differences Between CCID 4 and CCID 3

RFC 5622 inherits CCID 3's DCCP wire options (Loss Event Rate option `38`, Receive Rate option `36`, Loss Intervals option `37`, Dropped Packets option `42`, plus ECN Nonce / Send Loss Event Rate feature negotiation) and introduces four CCID 4-specific rules:

1. **Nominal packet size (`s_nom = 1460` bytes)**: The sender computes its allowed transmit rate `X_Bps` using a fixed nominal segment size of `1460` bytes rather than the application's actual small payload size.
2. **Header overhead deduction (`H = 36` bytes)**: To reflect real on-the-wire consumption (IPv4 + DCCP headers, or estimated L3/L4 header budget), CCID 4 scales the permitted payload rate by `s / (s + 36)` (using `H = 36` bytes in the CCID 4 profile).
3. **10 ms minimum inter-packet sending interval**: The sender MUST enforce a minimum interval of **10 ms** between consecutive data packets (a hard ceiling of **100 packets per second**), preventing small-packet flows from saturating router packet-forwarding budgets.
4. **Short loss-interval handling**: Following RFC 4828, CCID 4 specifies how the receiver measures loss intervals for very short intervals (`<= 2` RTTs) when multiple small packets are dropped within a single burst, ensuring the reported Loss Event Rate does not underestimate congestion.

## 3. Packet-Size Suitability and Feature Negotiation

- **Target payload regime**: CCID 4 is explicitly scoped to flows whose average application payload size is small (significantly below 1460 bytes) and whose packet rate stays at or below 100 pps. Flows sending large packets or high packet rates should use CCID 2 (TCP-like AIMD) or CCID 3 (standard TFRC).
- **DCCP feature negotiation**: Endpoints negotiate `Send Loss Event Rate` (feature 192) and select `CCID = 4` during the DCCP-Request / DCCP-Response handshake; if the peer does not support CCID 4, negotiation can fall back to CCID 3 or CCID 2.

## 4. Practical Takeaways

- **Explicit separation of framing and rate control**: CCID 4 demonstrates a clean transport architecture where feedback wire formats (loss intervals, receive rate) are reused verbatim from CCID 3 while the sender's pacing/header-accounting law swaps in TFRC-SP.
