# Research Supplement: RFC 8336 -- The `ORIGIN` HTTP/2 Frame

- **Batch**: `21513-b361` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C478`-`C480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Nottingham and E. Nygren, _The ORIGIN HTTP/2 Frame_, RFC 8336 -- https://www.rfc-editor.org/rfc/rfc8336

## 1. Frame Format (`0x0c`) and Connection Coalescing Problem (C478)

In standard HTTP/2 (RFC 9113 Section 9.1.1), a client may coalesce requests for multiple origins onto a single TLS connection only if BOTH the server's TLS certificate covers the origin AND DNS resolution of the new hostname returns the same IP address. That DNS check adds round-trip latency and fails for multi-CDN / anycast deployments whose DNS responses differ across queries.

RFC 8336 defines the **`ORIGIN` HTTP/2 extension frame** (frame type `0x0c`, sent exclusively by the **server** on **stream `0`**) to explicitly declare the set of origins (the **Origin Set**) for which the server claims authority on that connection:

- **Wire Payload**: Zero or more `Origin-Entry` records, each consisting of:
  - `Origin-Len` (16-bit unsigned integer)
  - `ASCII-Origin` (exact `Origin-Len` bytes carrying the ASCII serialization of an `https://` origin, e.g., `https://api.example.com:443`)
- **No Defined Flags**: RFC 8336 defines zero flags on `ORIGIN` (unknown flags MUST be ignored per HTTP/2 extension rules); `ORIGIN` frames received on any non-zero stream or sent by a client MUST be ignored.

## 2. Origin Set Construction, Certificate Authority, and Empty Frames (C479)

- **Initializing the Origin Set**: Before receiving any `ORIGIN` frame, a client's Origin Set is uninitialized (falling back to standard RFC 9113 DNS + certificate coalescing). Upon receiving the **first** `ORIGIN` frame on the connection, the client initializes the Origin Set to empty and adds each valid `ASCII-Origin` entry (subsequent `ORIGIN` frames append to the Origin Set).
- **Empty `ORIGIN` Frame**: A server sending an empty `ORIGIN` frame (0 entries) explicitly signals that the connection MUST NOT be coalesced for _any_ other origins (even if the TLS certificate is a wildcard or multi-SAN cert).
- **Mandatory TLS Certificate Verification**: Listing an origin in an `ORIGIN` frame **replaces the DNS IP-overlap check**, NOT certificate authentication. A client MUST STILL verify that the server's presented TLS certificate is valid for each listed `ASCII-Origin` (per RFC 9110/6125); entries not covered by the certificate MUST be ignored.
- **`421 Misdirected Request` Fallback**: Even with `ORIGIN`, a server may still respond `421` if routing state changes, prompting the client to retry on a fresh connection.

## 3. Spec-Gen Invariants and Test Targets (C480)

- **Origin Serialization Rules**: Entries must be exact ASCII origin tuples (`scheme "://" host [ ":" port ]`) without path/query/fragment or wildcards (`*.example.com` is NOT a valid `ASCII-Origin` entry and MUST be ignored).
- **HTTP/2 Coalescing Test Targets**:
  1. Verify a client receiving `ORIGIN(["https://b.example"])` on a connection whose TLS cert covers both `a.example` and `b.example` coalesces requests for `b.example` without waiting for DNS IP-overlap confirmation.
  2. Verify an `ORIGIN` entry whose host is NOT covered by the connection's TLS SAN/CN is ignored and never coalesced.
  3. Verify an empty `ORIGIN([])` frame prevents coalescing requests for another SAN-covered hostname onto that connection.
  4. Verify an `ORIGIN` frame received on stream `!= 0` or containing wildcard syntax (`https://*.example`) is ignored without tearing down the connection.
- **Primary Source**: M. Nottingham and E. Nygren, _The ORIGIN HTTP/2 Frame_, RFC 8336 -- https://www.rfc-editor.org/rfc/rfc8336
- **Empty `ORIGIN` Frame**: A server sending an empty `ORIGIN` frame (0 entries) explicitly signals that the connection MUST NOT be coalesced for _any_ other origins (even if the TLS certificate is a wildcard or multi-SAN cert).
