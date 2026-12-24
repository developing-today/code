# IETF RFC 2920 (STD 60): SMTP Service Extension for Command Pipelining

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track E (`E796-E798`)
- **Batch**: `21513-b602` (`offset-producer-seat`)

## 1. Specification Overview

IETF RFC 2920 (Internet Standard, STD 60, September 2000; obsoleting RFC 2197) defines the `PIPELINING` SMTP service extension so an SMTP server can advertise its ability to accept groups of multiple SMTP commands in a single TCP send operation. On high-latency network links, pipelining removes per-command round-trip stalls across `MAIL FROM`, multiple `RCPT TO`, and `DATA` command sequences.

## 2. Client & Server Protocol Invariants

1. **Server Input-Buffer Preservation**:
   - Servers supporting `PIPELINING` MUST NOT flush the TCP input buffer when an individual SMTP command fails, and MUST NOT lose unread bytes buffered in process memory across command boundaries.
   - Servers MUST properly propagate command failures (for example, rejecting `DATA` when all preceding pipelined `RCPT TO` commands failed) and SHOULD emit response text that implicitly or explicitly identifies which command each response matches.
2. **Client Response Framing & Deadlock Avoidance**:
   - Clients MUST NOT confuse separate responses to multiple pipelined commands with a single multiline SMTP reply: each command consumes one or more response lines terminated by a final line without a hyphen (`-`) between the 3-digit reply code and response text.
   - Clients MUST flush their output buffer at synchronization points and check for incoming server responses to prevent TCP send/receive deadlocks when large command groups fill socket buffers.
3. **Extension Lineage**: Built on the ESMTP extension framework (RFC 1425 / RFC 1869) and earlier pipelining drafts (RFC 1854, RFC 2197), carrying forward identical wire semantics as STD 60.

## 3. Primary References

- IETF RFC 2920 / STD 60 (RFC Editor): https://www.rfc-editor.org/info/rfc2920/
- IETF STD 60 Subseries Record: https://www.rfc-editor.org/info/std60
