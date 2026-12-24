# Research Supplement: RFC 9040 -- TCP Control Block Interdependence

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b423` / Track B / `B562-B564`
- Primary Source: https://www.rfc-editor.org/info/rfc9040/

## Overview

RFC 9040 (J. Touch, M. Welzl, S. Islam; July 2021; Informational; obsoletes
RFC 2140) specifies how TCP implementations can share per-host-pair path and
congestion state stored in TCP Control Blocks (TCBs) across sequential or
concurrent TCP connections to the same peer. Sharing path metrics (such as
MSS, RTT estimates, `ssthresh`, and congestion window state) helps new
connections converge faster to steady-state behavior without changing wire
interoperability.

## Two Sharing Modes

1. **Temporal Sharing**:
   - Reuses cached TCB parameters from an earlier (now `CLOSED`) connection to
     the same host to initialize a subsequent connection, avoiding repeated
     slow-start discovery when path conditions remain stable.
2. **Ensemble Sharing**:
   - Shares TCB parameters among concurrently active connections to the same
     host, enabling aggregate congestion control and preventing multiple
     parallel flows from competing aggressively against each other or starving
     other traffic.

## Layering and Congestion Safety

- **Transport computation, network-layer scope**: RFC 9040 observes that while
  RTT, MSS, and congestion state are measured inside TCP using TCP headers,
  they reflect per-host-pair or per-path properties rather than purely
  per-socket state.
- **Avoidance of slow-start restart**: TCB interdependence delivers many
  benefits of application-layer multiplexing without forcing applications into
  a single head-of-line-blocking stream.
- **Long-timescale adaptation**: Appendix C discusses using temporal sharing
  over longer timescales to adapt TCP's initial window automatically rather
  than relying solely on a static global constant.

## Spec-Gen Takeaways

- Separate per-connection socket state (sequence numbers, receive window) from
  shareable per-path cache entries (MSS, SRTT/RTTVAR, `ssthresh`) with
  explicit cache expiration TTLs so stale path metrics never persist across
  routing changes.
- In ensemble sharing models, enforce aggregate congestion window limits across
  concurrent flows to the same destination so opening N sockets does not
  multiply aggregate burstiness by N.
