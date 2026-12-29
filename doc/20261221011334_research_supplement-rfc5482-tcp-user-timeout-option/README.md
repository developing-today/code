# Research Supplement: RFC 5482 -- TCP User Timeout Option (B622-B624)

- **Batch / Track**: `21513-b468` / Track B (`B622-B624`)
- **Primary Sources**:
  - IETF RFC 5482: TCP User Timeout Option (`https://www.rfc-editor.org/info/rfc5482/`)
  - RFC 5482 Full Text Mirror (`https://pike.lysator.liu.se/docs/ietf/rfc/54/rfc5482.xml`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Advisory Semantics

RFC 5482 (March 2009, Standards Track, L. Eggert & F. Gont) defines the **TCP User Timeout Option (UTO)**, allowing a TCP endpoint to advertise its local `USER TIMEOUT` preference to its peer.

- **Longer timeouts**: Enable connections to survive extended, predictable connectivity disruptions (e.g., intermittent mobile or space links) when both ends agree to retain state longer.
- **Shorter timeouts**: Allow busy servers to inform clients that they will drop connection state quickly during connectivity loss, bounding dead-peer resource retention.
- **Advisory / Unreliable exchange**: UTO does not alter subsequent segment processing and defines **no reliability handshake**. Implementations that do not support Kind 28 MUST silently ignore it per RFC 1122.

## 2. Wire Format (IANA TCP Option Kind 28)

| Field             | Size    | Specification                                                 |
| ----------------- | ------- | ------------------------------------------------------------- |
| `Kind`            | 8 bits  | MUST be `28` (allocated by IANA)                              |
| `Length`          | 8 bits  | MUST be `4` octets                                            |
| `G` (Granularity) | 1 bit   | `1` = minutes; `0` = seconds                                  |
| `User Timeout`    | 15 bits | Unsigned integer specifying suggested timeout in units of `G` |

**Reserved value**: A UTO option with `User Timeout = 0` (for either `G = 0` or `G = 1`) is reserved for future use; implementations MUST NOT send it and MUST ignore it on receipt.

## 3. Per-Connection State Variables

RFC 5482 models UTO behavior using four per-connection state variables:

1. `USER_TIMEOUT`: Standard RFC 793 user timeout governing how long unacknowledged transmitted data may remain before TCP aborts the connection.
2. `ADV_UTO`: Value advertised to the remote peer (defaults to the system-wide default `USER_TIMEOUT` if unspecified).
3. `ENABLED` (Boolean, default `false`): Controls both sending and processing received UTO options.
4. `CHANGEABLE` (Boolean, default `true`): Indicates whether `USER_TIMEOUT` may be adjusted by a received peer UTO; becomes `false` when the local application explicitly sets `USER_TIMEOUT`.

## 4. Security and Operational Guardrails

1. **Bounded Clamping**: Accepting arbitrary large peer-advertised timeouts amplifies state-exhaustion DoS risk. RFC 5482 requires configurable **upper and lower limits** on accepted `USER_TIMEOUT` adjustments and confirms TCP may still abort long-timeout connections to shed load.
2. **TCP Option Space Budget**: Because TCP headers have limited option space (40 bytes), UTO may be omitted if higher-priority options already consume available space.
3. **Interaction with Keep-Alives**: Combining local `TCP_USER_TIMEOUT` with keep-alive probes bounds dead-peer detection on both idle and actively transmitting connections.

## 5. Specification and Design Implications for `developing-today/code`

1. **Clamped Peer Hints**: Any transport or RPC protocol accepting peer timeout hints should enforce local min/max clamps and explicit `CHANGEABLE` overrides so local policy always wins over untrusted peer advertisements.
2. **Reserved-Zero Validation**: Wire parsers for bit-packed duration options should explicitly reject/ignore reserved zero payloads across all granularity flags.
