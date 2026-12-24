# IETF RFC 8866: SDP -- Session Description Protocol

- Story: `developing-today/code#21513` (Track C, cells `C781-C783`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 8866, "SDP: Session Description Protocol", January 2021 (`https://datatracker.ietf.org/doc/html/rfc8866`; obsoletes RFC 4566)

## 1. Role and Structure of SDP

The Session Description Protocol (SDP) is a text-based format for describing multimedia communication sessions (session announcement, session invitation, and offer/answer parameter negotiation per RFC 3264). SDP is **not** a transport or negotiation protocol by itself; it is a declarative payload carried by SIP, WebRTC signaling, RTSP, or SAP.

An SDP description consists of:

1. **Exactly one Session-Level Section** starting with `v=0` and continuing until the first `m=` line (or end of document).
2. **Zero or more Media-Level Sections**, each starting with an `m=` line and continuing until the next `m=` line or end of document.

Every line has the strict form `<type>=<value><CRLF>` where `<type>` is a single case-sensitive lowercase ASCII letter, with **no whitespace** around `=`.

## 2. Canonical Line Ordering

RFC 8866 enforces a strict grammar order (parsers MUST NOT reorder arbitrary lines when emitting):

### Session-Level Lines (in order)

| Type        | Req            | Meaning                                                                                                          |
| ----------- | -------------- | ---------------------------------------------------------------------------------------------------------------- |
| `v=`        | Mandatory      | Protocol version (always `v=0`)                                                                                  |
| `o=`        | Mandatory      | Originator and session identifier (`<username> <sess-id> <sess-version> <nettype> <addrtype> <unicast-address>`) |
| `s=`        | Mandatory      | Session name (non-empty UTF-8; single space or `-` if unnamed)                                                   |
| `i=`        | Optional       | Session information                                                                                              |
| `u=`        | Optional       | URI of description                                                                                               |
| `e=` / `p=` | Optional       | Email address / phone number                                                                                     |
| `c=`        | Conditional    | Connection information (mandatory at session level unless present in every `m=` section)                         |
| `b=`        | Optional       | Bandwidth information (`CT`, `AS`, `TIAS`)                                                                       |
| `t=`        | Mandatory (1+) | Active session timing (`<start-time> <stop-time>`, `0 0` for unbounded/WebRTC)                                   |
| `r=` / `z=` | Optional       | Repeat times / time zone adjustments                                                                             |
| `a=`        | Optional (0+)  | Session-level attributes (property `a=<flag>` or value `a=<attr>:<val>`)                                         |

Note: RFC 8866 **obsoletes** `k=` (encryption keys) as insecure; implementations MUST NOT generate `k=` lines.

### Media-Level Lines (in order per `m=`)

`m=` (mandatory: `<media> <port> <proto> <fmt> ...`), followed optionally by `i=`, `c=`, `b=`, and `a=` (media-level attributes).

## 3. Key Updates from RFC 4566 to RFC 8866

- **Deprecates `k=`**: Removes plaintext key transport from the specification.
- **Clarifies ABNF & IPv6**: Tightens ABNF rules for `<unicast-address>`, `FQDN`, IPv4/IPv6 addresses, and `a=charset` (UTF-8 default).
- **Clarifies `a=` Scoping and Unknown Attributes**: Parsers MUST ignore unrecognized `a=` attributes rather than failing session setup, enabling forward-compatible extensions (ICE, DTLS fingerprint, BUNDLE, `dcmap`, `dcsa`, `rid`, `simulcast`).
- **Source-Filter & Multiplexing Alignment**: Aligns SDP core syntax with modern WebRTC / BUNDLE / RTP-mux specifications published in the same RFC 88xx cluster.

## 4. Parser Security and Interop Guardrails

1. **Line Termination**: Accept `CRLF` (canonical) and handle stray `LF` cautiously without allowing header/line-injection across signaling boundaries.
2. **Strict `o=` Version Monotonicity**: In Offer/Answer (RFC 3264), `<sess-version>` MUST increment whenever the session description changes, while `<sess-id>` remains constant for the session lifetime.
3. **Unknown Attribute Tolerance**: Rejecting unknown `a=` lines breaks WebRTC/SIP upgrades; validate only required lines and known attributes.

## 5. Relevance to `developing-today/code`

Any Rust or Go SDP parser/serializer in `developing-today/code` streaming or RTC components should target RFC 8866's updated ABNF directly (enforcing `v=0`..`t=` ordering, rejecting `k=`, tolerating unknown `a=` attributes, and preserving `o=` version monotonicity).
