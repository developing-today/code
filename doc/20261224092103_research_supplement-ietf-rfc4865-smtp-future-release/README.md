# IETF RFC 4865: SMTP Submission Service Extension for Future Message Release (`FUTURERELEASE`)

- **Track / Cells**: Track E (`E826-E828`)
- **Batch**: `21513-b625`
- **Primary Sources**:
  - [RFC 4865: SMTP Submission Service Extension for Future Message Release (G. White & G. Vaudreuil, May 2007, Proposed Standard)](https://datatracker.ietf.org/doc/html/rfc4865)
  - [IANA Simple Mail Transfer Protocol (SMTP) Service Extensions Registry](https://www.iana.org/assignments/smtp)

## Overview

RFC 4865 defines the `FUTURERELEASE` SMTP Message Submission extension (updating RFC 3463 enhanced status codes and RFC 3464 delivery status notifications). It enables a mail user agent (MUA) to submit a message immediately while instructing the Message Submission Agent (MSA) to hold the message in queue until a specified future interval or UTC timestamp before releasing it for delivery.

## EHLO Advertisement and `MAIL FROM` Parameters

- **Submission-only scope**: Per IANA SMTP Service Extension registration, `FUTURERELEASE` is restricted to Message Submission (port 587/465) and **MUST NOT** be used on general relay SMTP ports.
- **EHLO response**: Advertises the maximum hold interval (in seconds) and the maximum future release timestamp in UTC:
  ```text
  S: 250 FUTURERELEASE 86400 2030-01-02T00:00:00Z
  C: MAIL FROM:<news@example.com> HOLDFOR=3600
  S: 250 OK
  ```
- **Mutually exclusive hold parameters on `MAIL FROM`**:
  - `HOLDFOR=<seconds>`: Hold the message for the specified relative delay in seconds (must not exceed the server's advertised maximum interval).
  - `HOLDUNTIL=<UTC date-time>`: Hold the message until an RFC 3339 UTC timestamp (must not exceed the server's advertised maximum date/time).
- **Validation and error handling**: A client may supply at most one hold parameter per transaction. If a parameter is syntactically invalid, exceeds the server's advertised bounds, or appears more than once, the server rejects the command with SMTP reply code `501`.

## Relevance to `developing-today/code`

Documents submission-side scheduled delivery parameters, UTC normalization, and `501` parameter validation rules for SMTP client and MSA implementations.
