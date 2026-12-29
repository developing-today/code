# Research Supplement: IETF RFC 3886 -- Extensible Message Format for Message Tracking Responses (`message/tracking-status`)

- **Track / Cells**: Track E (`E838-E840`)
- **Batch**: `21513-b634` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.rfc-editor.org/info/rfc3886/

## Overview

IETF RFC 3886 (E. Allman, September 2004, Proposed Standard) defines the `message/tracking-status` MIME media type for Message Tracking Status Notifications (MTSNs). An MTSN carries structured delivery-state responses returned by a Tracking Server in answer to a Message Tracking Query Protocol (MTQP, RFC 3887) request for a message marked with the ESMTP `MTRK` extension (RFC 3885) under the Message Tracking Model (RFC 3888).

## Structure of an MTSN

An MTSN consists of a per-message header block followed by one or more blank-line-delimited per-recipient blocks:

- **Per-Message MTSN Fields**: Appear at most once per MTSN and correlate the tracking response with the original message transaction (including `Reporting-MTA` and envelope metadata).
- **Per-Recipient MTSN Fields**:
  - `Original-Recipient` (optional) and `Final-Recipient` (required, per RFC 3464).
  - `Action` (required): Records the MTA's handling outcome for the recipient, extending RFC 3464 syntax with tracking-specific values such as `opaque` (no further status information is available or forthcoming) and `expanded` (delivered to a mailing list).
  - `Status` (required): Enhanced status code; a `2.1.9` status code MUST be used exclusively with a `relayed` action.
  - `Remote-MTA`, `Last-Attempt-Date` (required if any delivery attempt was made and `Action` is not `opaque`; MUST NOT be included if no delivery attempt occurred), and `Will-Retry-Until`.

## Security and Confidentiality Rules

- **Forgery**: Malicious servers could return fabricated tracking responses to misdirect clients; integrity relies on MTQP transport/authentication controls.
- **Mailing List Privacy**: Tracking algorithms MUST NOT allow tracking through mailing list expansions. When a tracked message is delivered to a list, the server MUST respond with an `expanded` action and MUST NOT disclose list membership.
