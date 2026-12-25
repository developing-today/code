# Research Supplement: RFC 4251 The Secure Shell (SSH) Protocol Architecture

- **Batch**: `21513-b354` (`code-producer-seat`)
- **Track / Cells**: Track B (`B469`-`B471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. Ylonen and C. Lonvick (Ed.), _The Secure Shell (SSH) Protocol Architecture_, RFC 4251, January 2006 -- https://www.rfc-editor.org/rfc/rfc4251

## 1. Layered Protocol Architecture and Wire Data Types (B469)

RFC 4251 defines the overarching architecture, shared binary data representations, naming conventions, and security model for the SSHv2 protocol suite:

1. **Three-Layer Decomposition**:
   - **Transport Layer (RFC 4253)**: Server host-key authentication, Diffie-Hellman key exchange, symmetric confidentiality, integrity (MAC/AEAD), and optional compression over TCP/22.
   - **User Authentication Protocol (RFC 4252)**: Client-to-server authentication (`publickey`, `password`, `hostbased`, `keyboard-interactive`) bound to the transport `session_id`.
   - **Connection Protocol (RFC 4254)**: Multiplexes encrypted logical channels (`session`, `direct-tcpip`, `forwarded-tcpip`, `x11`) over the authenticated transport.
2. **Canonical Binary Wire Types (Section 5)**:
   - `byte` (8-bit unsigned), `boolean` (`0` = FALSE; non-zero = TRUE, MUST encode TRUE as `1`), `uint32` (big-endian 32-bit unsigned), `uint64` (big-endian 64-bit unsigned).
   - `string`: 4-byte big-endian `uint32` byte length followed by raw octets (NOT null-terminated).
   - `mpint`: Multiple-precision two's-complement big-endian integer encoded as a `string`, using the minimum number of bytes; zero is encoded as 0 bytes; positive integers with MSB set (`0x80`) MUST carry a leading `0x00` byte; unnecessary leading `0x00` or `0xFF` bytes are forbidden.
   - `name-list`: `string` containing a comma-separated list of US-ASCII identifiers (no whitespace, no empty names, no trailing comma).

## 2. Algorithm Naming, Message Number Ranges, and Trust Model (B470)

- **Namespace Partitioning (Section 6)**:
  - Standard IANA-registered algorithm/method names MUST NOT contain `@` (e.g., `ssh-ed25519`, `chacha20-poly1305@openssh.com` is a vendor extension).
  - Vendor-defined extensions use `<name>@<domain>` (e.g., `curve25519-sha256@libssh.org`, `ext-info-c`), preventing namespace collisions without central registration.
- **Message Number Allocation (Section 7)**:
  - `1..19`: Transport layer generic (`DISCONNECT`, `IGNORE`, `UNIMPLEMENTED`, `DEBUG`, `SERVICE_REQUEST`, `SERVICE_ACCEPT`).
  - `20..29`: Algorithm negotiation (`KEXINIT`, `NEWKEYS`).
  - `30..49`: Key exchange method-specific.
  - `50..59`: User authentication generic (`USERAUTH_REQUEST`, `FAILURE`, `SUCCESS`, `BANNER`).
  - `60..79`: User authentication method-specific.
  - `80..127`: Connection protocol (`GLOBAL_REQUEST`, `CHANNEL_OPEN`, `CHANNEL_DATA`, `CHANNEL_CLOSE`).
  - `128..191`: Reserved for client protocols; `192..255`: Local extensions.
- **Host-Key Trust (TOFU vs. PKI)**: RFC 4251 explicitly permits both centralized PKI/DNSSEC host-key distribution and Trust-On-First-Use (TOFU) local host-key databases (`known_hosts`), warning that accepting unknown keys without verification exposes the initial connection to active MITM attacks.

## 3. Security Considerations and Spec-Gen Invariants (B471)

- **No Covert-Channel / Traffic-Analysis Protection**: Standard SSH encrypts payloads and packet lengths (in EtM/AEAD modes), but does not eliminate timing or packet-size side channels unless `SSH_MSG_IGNORE` padding is applied.
- **Wire Codec & Architecture Test Targets**:
  1. Verify `mpint` encoding of `0` is `00 00 00 00`, `0x80` is `00 00 00 02 00 80`, and `-1` is `00 00 00 01 ff`; reject non-minimal leading `0x00`/`0xFF` padding on decode.
  2. Verify `boolean` encodes `true` as `0x01` and accepts any non-zero byte as `true` on decode.
  3. Verify `name-list` rejects empty names (`"a,,b"`), leading/trailing commas, or non-ASCII bytes.
  4. Verify vendor algorithm names contain `@` with a valid domain suffix, while standard names contain only printable US-ASCII excluding `@` and `,`.
- **Primary Source**: T. Ylonen and C. Lonvick (Ed.), *The Secure Shell (SSH) Protocol Architecture*, RFC 4251, January 2006 -- https://www.rfc-editor.org/rfc/rfc4251
