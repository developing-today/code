# Research Supplement: IETF RFC 3885 -- SMTP Service Extension for Message Tracking (`MTRK`)

- **Track / Cells**: Track E (`E835-E837`)
- **Batch**: `21513-b632` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.rfc-editor.org/info/rfc3885/

## Overview

IETF RFC 3885 (E. Allman and T. Hansen, September 2004, Proposed Standard, updates RFC 3461) defines an Extended SMTP (ESMTP) service extension allowing a submitting client to mark an email message for future status tracking. Message tracking is positioned as a last-resort diagnostic mechanism alongside Delivery Status Notifications (RFC 3461), the Message Tracking Model and Requirements (RFC 3888), the `message/tracking-status` MIME type (RFC 3886), and the Message Tracking Query Protocol (MTQP, RFC 3887).

## ESMTP Extension and `MAIL` Parameter

- **EHLO Keyword**: `MTRK`, registered with IANA. No parameters are permitted on the `EHLO` keyword value itself.
- **`MAIL` Command Parameter**: Adds one optional parameter with keyword `MTRK` to the ESMTP `MAIL` command, carrying a tracking certifier derived from an originating secret authenticator (`A`).
- **`ENVID` Coordination**: Works in conjunction with the `ENVID` parameter from RFC 3461 to provide unique per-message identification across hops so tracking servers can correlate status records.
- **Forwarding Boundary**: Message Transfer Agents (MTAs) MUST NOT forward `MTRK` certifiers when performing mailing list expansion, preventing downstream list recipients or expanded hops from inheriting tracking privileges for the original submission.

## Security and Operational Considerations

- **Denial of Service**: Because servers persist tracking metadata for marked messages, an attacker could submit many small tracked messages to exhaust tracking storage. RFC 3885 permits sites to retroactively reduce their maximum retention period under load.
- **Confidentiality and Access Control**: The `mtrk-authenticator` secret must be unpredictable and never reused across messages; originating clients must protect the secret so only the originator (or an authorized delegate) can query tracking state via MTQP.
