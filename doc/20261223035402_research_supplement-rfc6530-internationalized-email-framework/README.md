# RFC 6530: Overview and Framework for Internationalized Email (EAI)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b566` (`offset-producer-seat`)
- **Cells**: `E751`, `E752`, `E753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

RFC 6530 (_"Overview and Framework for Internationalized Email"_, authored by John C. Klensin and Yangwoo Ko, published February 2012 as a Proposed Standard in the IETF Applications Area) defines the architectural framework for Email Address Internationalization (EAI), replacing the earlier experimental RFC 4952 (and obsoleting experimental downgrade-display drafts) to enable full UTF-8 Unicode characters in email local parts, domain names, and message headers.

## Core Architecture & Companion Standards

RFC 6530 frames a coordinated suite of Standards Track EAI specifications:

1. **SMTP Transport (`SMTPUTF8`, RFC 6531)**: Defines the SMTP service extension allowing envelope addresses (`MAIL FROM`, `RCPT TO`) and message headers to carry UTF-8 directly when both client and server advertise `SMTPUTF8`.
2. **Internationalized Message Headers (RFC 6532)**: Extends Internet Message Format header syntax to permit unencoded UTF-8 characters in header fields rather than relying solely on MIME encoded-words.
3. **Internationalized Delivery Status Notifications (RFC 6533)**: Adapts bounce/DSN formats to carry UTF-8 addresses and diagnostics safely.
4. **Access Protocols**: Complements IMAP UTF-8 extensions and POP3 UTF-8 extensions (such as RFC 6856) so mail user agents can retrieve and display internationalized messages end to end.

## Key Design Decisions vs. Experimental RFC 4952

- **Native UTF-8 Over In-Transit Downgrading**: Rather than relying on complex, lossy in-transit SMTP downgrading mechanisms (which broke digital signatures such as DKIM/S/MIME and created irreversible address transformations), the Standards Track EAI framework emphasizes end-to-end `SMTPUTF8` negotiation and clean rejection/bouncing when a next-hop server does not support `SMTPUTF8`, with downgrading relegated to edge/post-delivery adaptation where needed.
- **Local Part vs. Domain Part**: Domain parts interoperate with DNS via IDNA2008 / Punycode (A-labels) when needed for DNS resolution, while local parts before `@` are carried natively in UTF-8 without Punycode encoding.
- **Operational Considerations**: Highlights impacts on mailing lists, URI/IRI `mailto:` handling, address-as-identifier comparisons, and cryptographic header signatures.

## Primary Sources

- [RFC Editor: RFC 6530 -- Overview and Framework for Internationalized Email](https://www.rfc-editor.org/info/rfc6530/)
- [RFC Editor: RFCs about EAI](https://www.rfc-editor.org/subjects/eai/)
