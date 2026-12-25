# Research Supplement: RFC 7553 -- The Uniform Resource Identifier (URI) DNS Resource Record

- **Batch**: `21513-b368` (`code-producer-seat`)
- **Track / Cells**: Track E (`E487`-`E489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: P. Faltstrom and O. Kolkman, _The Uniform Resource Identifier (URI) DNS Resource Record_, RFC 7553 (June 2015) -- https://www.rfc-editor.org/info/rfc7553/

## 1. RRtype 256, Owner-Name Conventions, and Wire Format (E487)

RFC 7553 defines the class-independent DNS `URI` resource record (IANA RRTYPE `256`) to map a service-prefixed domain name directly to a full RFC 3986 URI (generalizing `SRV` beyond host + port without `NAPTR` regex complexity):

- **Owner Name Convention**: Encodes service and transport labels as underscore-prefixed labels (e.g., `_service._proto.example.com`), using the IANA Service Name and Transport Protocol Port Number Registry or Enumservice Registry.
- **RDATA Wire Format**:
  1. `Priority` (2 octets, unsigned big-endian `0..65535`): Lower values are tried first.
  2. `Weight` (2 octets, unsigned big-endian `0..65535`): Relative selection probability among records sharing the same `Priority`.
  3. `Target` (variable length, MUST be `> 0` octets): Raw URI octets (enclosed in double quotes in zone presentation format, stored **without** enclosing quotes on the wire). The target MUST NOT be an empty URI (`""`).
- **No Additional Section Processing**: `URI` records MUST NOT trigger DNS Additional Section processing.

## 2. Selection Semantics and Security Posture (E488)

- **Priority & Weighted Selection**: Clients MUST attempt reachable URIs with the lowest numeric `Priority` first and SHOULD distribute requests across equal-priority entries proportionally to `Weight`.
- **DNSSEC & Application-Layer Validation**: Because a `URI` RR can redirect a client to an arbitrary scheme, host, and path, RFC 7553 directs deployments to protect `URI` records with DNSSEC and instructs applications to treat discovered URIs with the same validation and TLS/application-layer authentication rigor as user-entered URIs.

## 3. Spec-Gen Invariants and Test Targets (E489)

- **DNS URI RR Codec & Resolver Test Targets**:
  1. Verify wire decoder rejects `URI` RDATA shorter than `5` octets (`2` priority + `2` weight + `>= 1` target octet) and rejects empty targets (`""`).
  2. Verify presentation-format parser strips enclosing double quotes from `Target` when encoding to wire RDATA and escapes/quotes cleanly when formatting back to zone text.
  3. Verify target selector always prefers lower `Priority` values before higher ones and respects relative `Weight` ratios within a tied priority tier.
  4. Verify malformed or disallowed URI schemes returned in `URI` RDATA are rejected by the application's URI allowlist before initiating connections.
- **Primary Source**: P. Faltstrom and O. Kolkman, *The Uniform Resource Identifier (URI) DNS Resource Record*, RFC 7553 (June 2015) -- https://www.rfc-editor.org/info/rfc7553/
