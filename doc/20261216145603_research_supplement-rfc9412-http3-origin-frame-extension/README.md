# RFC 9412: The ORIGIN Extension in HTTP/3 (Frame Type `0x0c`)

- **Batch**: `21513-b255` (`Track E`, cells `E337`-`E339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose and Relationship to HTTP/2 ORIGIN (RFC 8336)

RFC 9412 (_The ORIGIN Extension in HTTP/3_, Proposed Standard, June 2023; M. Bishop, HTTPBIS Working Group) registers the **`ORIGIN` frame** for HTTP/3 so an HTTP/3 server can explicitly advertise the set of origins (RFC 6454) for which a connection is authoritative -- known as the connection's **Origin Set**. This enables HTTP/3 clients to coalesce requests across multiple origins onto an existing QUIC connection without performing speculative DNS lookups or triggering unnecessary `421 Misdirected Request` responses, while also letting servers restrict coalescing by advertising an empty Origin Set.

## 2. Transport Mapping and Wire Format

| Property              | HTTP/2 (RFC 8336)                                    | HTTP/3 (RFC 9412)                                                                         |
| --------------------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| **Frame Type Code**   | `0x0c` (decimal 12)                                  | `0x0c` (decimal 12)                                                                       |
| **Stream Placement**  | Stream 0 (connection control)                        | Server's unidirectional **control stream** (server-to-client only)                        |
| **Flags Field**       | Generic HTTP/2 8-bit Flags field (unused / reserved) | **Omitted** -- HTTP/3 has no generic Flags field, and RFC 9412 defines no flags mechanism |
| **Length Encoding**   | Fixed 24-bit frame length                            | QUIC variable-length integer `Length (i)`                                                 |
| **Payload Semantics** | Zero or more `Origin-Entry` records                  | Identical payload semantics: zero or more `Origin-Entry` records                          |

### HTTP/3 Wire Layout (QUIC Notation)

```text
HTTP/3 Origin-Entry {
  Origin-Len (16),
  ASCII-Origin (..),
}

HTTP/3 ORIGIN Frame {
  Type (i) = 0x0c,
  Length (i),
  Origin-Entry (..) ...,
}
```

- **`Origin-Len (16)`**: Unsigned 16-bit integer giving the octet length of `ASCII-Origin`.
- **`ASCII-Origin (..)`**: Optional ASCII serialization of an origin (RFC 6454 Section 6.2) that the server asserts the connection is or could be authoritative for.

## 3. Connection Coalescing and Security Considerations

- **No New Security Surface Beyond RFC 8336 and HTTP/3**: RFC 9412 Section 3 explicitly notes that the frame introduces no security considerations beyond those already specified in the HTTP/2 ORIGIN specification and HTTP/3. Clients must still verify that the server's TLS certificate is authoritative for any advertised origin before coalescing requests onto the connection.
- **Empty `ORIGIN` Frame**: Sending an `ORIGIN` frame with zero `Origin-Entry` items clears or initializes an empty Origin Set, signaling to clients not to coalesce additional origins onto that connection.
- **Control-Stream Ordering**: Because HTTP/3 delivers `ORIGIN` frames on the server's unidirectional control stream, clients process them in order alongside `SETTINGS` without head-of-line blocking request streams.

## 4. Primary References

- RFC 9412: _The ORIGIN Extension in HTTP/3_ (June 2023): https://www.rfc-editor.org/info/rfc9412/
- IETF Datatracker history for RFC 9412: https://datatracker.ietf.org/doc/rfc9412/history/
