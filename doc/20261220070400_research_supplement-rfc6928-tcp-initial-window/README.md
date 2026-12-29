# Research Supplement: RFC 6928 -- Increasing TCP's Initial Window (IW10)

- **Batch**: `21513-b432` (`code-producer-seat`)
- **Track / Cells**: Track B (`B574-B576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc6928/ (J. Chu, N. Dukkipati, Y. Cheng, M. Mathis; IETF Experimental, April 2013)

## 1. Purpose and Scope

RFC 6928 specifies an experimental increase in TCP's permitted initial congestion window (`IW`, also known as `initcwnd`) from the RFC 3390 / RFC 5681 upper bound (roughly 3-4 segments / ~4 KB) up to **10 segments (IW10)**, or approximately 14,600 bytes on standard 1,500-byte Ethernet paths (`MSS = 1460`).

## 2. Upper-Bound Formula

RFC 6928 defines the permitted upper bound for a TCP sender's initial window as:

```text
IW = min(10 * MSS, max(2 * MSS, 14600))
```

- On standard Ethernet (`MSS = 1460` bytes), `10 * MSS = 14600` bytes.
- For larger MTUs/MSS values, capping at `max(2 * MSS, 14600)` prevents excessively large initial byte bursts while still allowing at least 2 full-sized segments.
- For smaller MSS values, `10 * MSS` caps the burst at 10 packets to avoid flooding narrow or high-overhead links.

## 3. Performance Benefits and Trade-Offs

- **Latency Reduction for Short Flows**: Raising `IW` from 3 segments to 10 segments allows small web responses and API payloads (up to ~14 KB on the wire, including TLS and HTTP headers) to complete in the first flight, saving up to several round-trip times (RTTs) during initial slow start.
- **Fast Recovery and SACK Compatibility**: With a larger initial window, loss recovery is much more likely to trigger Fast Retransmit via duplicate ACKs (rather than waiting for a retransmission timeout), especially when combined with TCP SACK (RFC 2018) and Early Retransmit (RFC 5827).
- **Receiver Window Coordination**: To realize IW10 in practice, receivers should advertise an initial receive window (`rwnd`) of at least 10 segments unless path constraints warrant a smaller window.
- **Congestion Considerations**: Because IW10 is a one-time initial burst and standard congestion control backoff remains in force after loss, large-scale measurements reported in RFC 6928 showed significant latency gains without causing persistent congestion collapse, though RFC 6928 explicitly notes that evidence does not justify raising `IW` arbitrarily above 10 on the general Internet.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 6928 URL resolves and verify the IW formula and publication metadata (April 2013, Experimental).
