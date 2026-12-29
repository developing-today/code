# Research Supplement: IETF RFC 3865 -- A No Soliciting SMTP Service Extension

- **Batch**: `21513-b641` (`code-producer-seat`)
- **Track / Cells**: Track E (`E847-E849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - C. Malamud, _A No Soliciting Simple Mail Transfer Protocol (SMTP) Service Extension_, IETF Proposed Standard, September 2004 (DOI: `10.17487/RFC3865`): https://www.rfc-editor.org/info/rfc3865/
  - Related companion: RFC 4095 (_Attaching Meaning to Solicitation Class Keywords_, May 2005): https://www.rfc-editor.org/info/rfc4095/

## Overview

RFC 3865 defines the `NO-SOLICITING` SMTP service extension (per RFC 2821), enabling receiving MTAs, senders, and relaying MTAs to declare and assert **solicitation class keywords** during SMTP transport and inside message headers. The specification explicitly scopes itself to signaling assertions and does not define cryptographic authentication or legal consent.

## Protocol Mechanics

- **EHLO Advertisement**: A supporting SMTP server advertises `NO-SOLICITING` in its `EHLO` response with an optional parameter containing a comma-separated list of zero or more **solicitation class keywords** signifying classes of solicitations that are not accepted. There is no default solicitation class keyword.
- **Extended `MAIL FROM` Command**: Adds the `SOLICIT` parameter carrying solicitation class keywords, increasing the maximum potential length of the `MAIL FROM` command line by `1007` characters.
- **Message Header (`Solicitation:`)**: Registers the `Solicitation:` header field in the IANA Permanent Message Header Field Registry (per RFC 3864) to carry solicitation class keywords within the message itself.
- **Trace Fields (`Received:`)**: Documents the use of structured comments in `Received:` trace fields so intermediate MTAs can record observed solicitation class keywords during relay.
- **Absence-of-Extension Rule**: Non-use of the `NO-SOLICITING` extension by a receiving MTA **SHALL NOT** be interpreted by a sender as consent to receive unsolicited mail.

## Companion Resolution & Security Considerations

- **Domain-based keywords & RFC 4095**: Solicitation class keywords are structured around domain names (and RFC 4095 defines a DDDS/NAPTR `no-solicit` service tag to resolve a keyword to a descriptive URI).
- **Trust boundary**: Because RFC 3865 provides no built-in sender authentication, a sender or intermediate MTA could forge or omit solicitation keywords; receivers must pair keyword inspection with independent policy or authentication controls.

## Applicability to `developing-today/code`

When implementing or auditing SMTP `EHLO` parsers, `MAIL FROM` line-length limits (+1007 octets for `NO-SOLICITING`), or RFC 3864 permanent mail header registries in `developing-today/code`, account for `NO-SOLICITING` and the `Solicitation:` header per RFC 3865.
