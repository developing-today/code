# RFC 9292: Binary Representation of HTTP Messages

- **Batch**: `21513-b222` (`offset-producer-seat`, Track E `E292`-`E294`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: IETF RFC 9292 (August 2022), _Binary Representation of HTTP Messages_, M. Thomson and C. A. Wood (`https://www.rfc-editor.org/info/rfc9292/`)

## 1. Scope and Media Type

RFC 9292 defines a compact binary wire encoding for HTTP/1.1, HTTP/2, and HTTP/3 message semantics under the `message/bhttp` media type. Unlike version-specific HTTP transports, Binary HTTP (bHTTP) omits transport-level framing details and serializes the semantic components of Section 6 of RFC 9110: framing indicator, control data, informational responses (for responses), header section, content, trailer section, and optional trailing zero-byte padding. It is used as the inner message format for Oblivious HTTP (RFC 9458) and offline or store-and-forward HTTP exchanges.

## 2. Variable-Length Integers and Framing Indicator

All length prefixes and framing integers use the QUIC variable-length integer encoding (RFC 9000 Section 16), which caps any single known-length section at `2^62 - 1` bytes. Every binary HTTP message starts with a single framing indicator integer:

| Framing Indicator | Message Kind  | Length Mode          |
| ----------------- | ------------- | -------------------- |
| `0`               | HTTP Request  | Known-Length         |
| `1`               | HTTP Response | Known-Length         |
| `2`               | HTTP Request  | Indeterminate-Length |
| `3`               | HTTP Response | Indeterminate-Length |

Any value other than `0`..`3` is invalid and must be rejected by the decoder.

## 3. Known-Length vs. Indeterminate-Length Encoding

1. **Known-Length (`0`, `1`)**: Each field section (headers, trailers) and the message content is preceded by its exact byte length as a variable-length integer. Known-length encoding simplifies single-pass buffer allocation and is the dominant mode for Oblivious HTTP payloads.
2. **Indeterminate-Length (`2`, `3`)**: Designed for streaming producers that do not know section sizes up front. Each field section is terminated by a zero-length field line (a `0` integer), and content is transmitted as a sequence of length-prefixed chunks ending with a `Content Terminator` integer of `0`. Indeterminate-length content has no `2^62 - 1` total size cap.
3. **Informational Responses (`1xx`)**: Responses may include zero or more informational responses (each carrying a `1xx` status code and a field section) before the final response control data.

## 4. Truncation and Padding Rules

- **Truncation (Section 3.8)**: A valid bHTTP message may be truncated before any trailing empty field section or empty content length prefix; decoders treat omitted trailing sections as empty.
- **Padding**: Zero or more zero-valued (`0x00`) bytes may follow the trailer section to obscure message length against traffic-analysis side channels. Any non-zero byte in the padding region is a decoding error.

## 5. Implementation Checklist for Parsers

- Validate framing indicator strictly in `{0, 1, 2, 3}` before reading control data.
- Enforce lowercase field names and reject malformed pseudo-header or control-data sequences (method, scheme, authority, path for requests; status code for responses).
- Support graceful truncation when EOF occurs on a section boundary while rejecting truncated mid-field or mid-chunk payloads.
- Verify that every trailing byte after the final section is strictly `0x00`.
- **Primary Source**: IETF RFC 9292 (August 2022), _Binary Representation of HTTP Messages_, M. Thomson and C. A. Wood (`https://www.rfc-editor.org/info/rfc9292/`)
  | Framing Indicator | Message Kind | Length Mode |
  | --- | --- | --- |
  | `0` | HTTP Request | Known-Length |
  | `1` | HTTP Response | Known-Length |
  | `2` | HTTP Request | Indeterminate-Length |
  | `3` | HTTP Response | Indeterminate-Length |
