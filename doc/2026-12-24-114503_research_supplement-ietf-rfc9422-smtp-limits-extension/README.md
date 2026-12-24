# Research Supplement: IETF RFC 9422 SMTP LIMITS Service Extension

- Batch: `21513-b645` (`code-producer-seat`)
- Track / Cells: Track E (`E853-E855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://www.rfc-editor.org/info/rfc9422/

## Overview

IETF RFC 9422 (Standards Track, February 2024, Ned Freed) defines the `LIMITS`
service extension for SMTP, message submission, and LMTP, along with the IANA
"SMTP Server Limits" registry. It allows a server to advertise session-level
operational limits in its `EHLO` (or `LHLO` for LMTP) response before the
client begins transmitting transactions.

## Core Specification Points

1. **EHLO/LHLO Keyword and Syntax**: Servers advertise the `LIMITS` keyword in
   the `EHLO` (or `LHLO`) response followed by one or more space-separated
   limit tokens (typically `name=value` pairs governed by ABNF in Section 3).
2. **Zero New Verbs or Command Changes**: The extension introduces no new SMTP
   commands and does not alter any existing SMTP command syntax; it purely
   communicates server policy upfront so conforming clients can adapt batching
   and connection reuse without triggering avoidable error replies.
3. **IANA SMTP Server Limits Registry**: Creates a new registry under the IANA
   "MAIL Parameters" group with a "Specification Required" registration policy.
   Each registered entry specifies the limit name, value syntax (ABNF
   preferred), semantics, protocol scope restrictions (SMTP, submission, or
   LMTP), and security considerations.
4. **Security Considerations**: Highlights two asymmetric risks: a malicious
   server can advertise overly restrictive limits to inflate client resource
   consumption, while a malicious client can inspect advertised limits to tune
   delivery of unwanted messages.

## Implementation Notes for Protocol Specs

- Parse `LIMITS` parameters per-session after `EHLO`/`LHLO`, and refresh them
  if `EHLO` is re-issued after `STARTTLS` or `AUTH`.
- Ignore unrecognized limit names gracefully for forward compatibility with
  future IANA "SMTP Server Limits" registrations.
