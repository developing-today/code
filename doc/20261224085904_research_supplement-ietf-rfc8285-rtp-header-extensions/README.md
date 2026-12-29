# IETF RFC 8285: A General Mechanism for RTP Header Extensions

- **Track / Cells**: Track B (`B826-B828`)
- **Batch**: `21513-b624`
- **Primary Source**:
  - [RFC 8285: A General Mechanism for RTP Header Extensions (D. Singer, H. Desineni, R. Even, Ed., October 2017, Standards Track)](https://www.rfc-editor.org/info/rfc8285/)

## Overview

RFC 8285 (obsoleting RFC 5285) standardizes a general, extensible framing mechanism for carrying multiple metadata extension elements inside the Real-time Transport Protocol (RTP) header extension area. Rather than statically assigning extension types, each extension is identified globally by an absolute URI (RFC 3986) and mapped out-of-band (for example, via SDP `a=extmap`) to a compact local identifier (`ID`) valid for the session.

## Framing Forms and Identifiers

- **Element structure**: An RTP header extension carries a sequence of extension elements (each with a local `ID` and length) plus optional zero-byte padding.
- **One-byte vs. two-byte forms**:
  - The one-byte header form provides compact framing for small local IDs and short payloads.
  - The two-byte header form supports wider local IDs and longer extension payloads.
- **Mixed-mode negotiation (`extmap-allow-mixed`)**: The major update over RFC 5285 is allowing both one-byte and two-byte header extensions within the **same RTP stream** (though never mixed inside the same single RTP packet), negotiated via the SDP attribute `extmap-allow-mixed`.
- **Reserved ID 0**: Local ID `0` is strictly reserved for padding and MUST NOT be assigned to an extension or carry a non-zero length field.

## Transmission and Registry Rules

1. **Selective transmission**: To conserve bandwidth, header extensions should be transmitted only when needed -- for example, at most once per independently decodable set of media packets when packets share fate.
2. **BUNDLE directionality**: Supports specifying directionality per repeated extension URI within an SDP BUNDLE group.
3. **IANA Registry**: Updates the IANA **RTP Compact Header Extensions** registry to reference RFC 8285, recording extension naming URIs, formal specification references, and short functional descriptions.

## Relevance to `developing-today/code`

Provides the canonical wire-format and SDP negotiation rules for RTP/WebRTC header extensions (such as audio levels, video orientation, transport-wide congestion control, and SRTP header-extension encryption under RFC 6904).
