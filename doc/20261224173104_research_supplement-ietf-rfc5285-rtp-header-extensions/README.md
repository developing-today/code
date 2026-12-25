# Research Supplement: IETF RFC 5285 -- A General Mechanism for RTP Header Extensions

- **Batch**: `21513-b642` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B850-B852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - D. Singer, H. Desineni, _A General Mechanism for RTP Header Extensions_, IETF Proposed Standard, July 2008: https://www.rfc-editor.org/rfc/rfc5285.html
  - Successor specification: RFC 8285 (D. Singer, H. Desineni, R. Even, Ed., October 2017, obsoletes RFC 5285): https://www.rfc-editor.org/info/rfc8285/

## Overview

RFC 5285 defines a general, multiplexed framing mechanism inside the RTP fixed header extension block (when the RTP `X` bit is set), allowing multiple small per-packet metadata extensions (such as audio levels, absolute send time, video orientation, or SDES items per RFC 7941) to coexist cleanly in the same RTP packet without conflicting profile definitions.

## Wire Framing & Element Rules

- **Header extension structure**: Within the RTP header extension, a sequence of extension elements is packed with optional zero-byte padding to a 32-bit word boundary.
- **One-Byte Header Form (`0xBEDE`)**: Identified by setting the 16-bit "defined by profile" field to `0xBEDE`. Each element has a 1-byte header containing a 4-bit local identifier (`ID`, values `1..14`; `0` is reserved for padding; `15` signals termination) and a 4-bit length field (`L`, encoding `L + 1` data bytes, i.e., `1..16` bytes).
- **Two-Byte Header Form**: Supports longer extension payloads (up to 255 bytes) and wider local ID ranges (`1..255`), using a 1-byte `ID` followed by a 1-byte `length` (0..255 bytes).
- **Local ID discipline**: Local IDs have no static global allocation; each distinct extension URI MUST be mapped to a unique local ID out of band (e.g., via SDP `a=extmap`). `ID = 0` is strictly reserved for padding and MUST NOT carry an associated length field greater than `0`.

## Transmission Guidance & Evolution to RFC 8285

- **Send only when needed**: To avoid unnecessary MTU expansion, extensions should only be included when required (for example, at most once per independently decodable set of media frames when packets share fate).
- **IANA Registry**: Established the _RTP Compact Header Extensions_ registry mapping extension URIs to formal specifications.
- **RFC 8285 update**: RFC 8285 obsoleted RFC 5285 in October 2017 primarily to permit mixing one-byte and two-byte header extension packets within the same RTP stream (though still never within the same packet), negotiated via the SDP `a=extmap-allow-mixed` attribute.

## Applicability to `developing-today/code`

When building or auditing RTP packet parsers and SDP negotiators in `developing-today/code`, enforce `0xBEDE` profile validation, unique negotiated local IDs (`ID != 0`), padding-byte skipping, and RFC 8285 `extmap-allow-mixed` compatibility.
