# Research Supplement: RFC 4716 -- The SSH Public Key File Format

- **Batch**: `21513-b360` (`code-producer-seat`)
- **Track / Cells**: Track B (`B478`-`B480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. Galbraith and R. Thayer, _The Secure Shell (SSH) Public Key File Format_, RFC 4716 -- https://www.rfc-editor.org/rfc/rfc4716

## 1. File Envelope, Line Length, and Base64 Body (B478)

RFC 4716 defines the standard interoperable ASCII file format for exchanging SSH public keys across heterogeneous implementations (distinct from OpenSSH's single-line `authorized_keys` format; convertible via `ssh-keygen -e -m RFC4716` / `ssh-keygen -i -m RFC4716`):

- **Begin / End Markers**:
  - Opening line MUST be exactly: `---- BEGIN SSH2 PUBLIC KEY ----`
  - Closing line MUST be exactly: `---- END SSH2 PUBLIC KEY ----`
  - Implementations MUST ignore any text before the begin marker or after the end marker.
- **Line-Length Limit**: Every line in the encoded key file MUST be **at most 72 characters** (excluding the line terminator `CR`, `LF`, or `CRLF`), ensuring safe transport through legacy email gateways and terminal copy-paste.
- **Key Body**: Standard Base64 encoding (RFC 4648) of the exact SSH wire-format public key blob (RFC 4253 Section 6.6: `string algorithm_name` + algorithm-specific key fields), wrapped to `<= 72` characters per line.

## 2. Optional Metadata Headers and Line Continuation (B479)

Between the `BEGIN` marker and the Base64 body, an RFC 4716 file MAY include zero or more `Header-tag: Header-value` lines:

- **Header Syntax**:
  - `Header-tag`: Case-insensitive US-ASCII token (`1..64` characters, letters/digits/hyphen), followed by `:` and optional whitespace.
  - `Header-value`: UTF-8 text (`0..1024` bytes); if a header line would exceed 72 characters, it MUST be folded by placing a **backslash (`\`) as the final character** before the line break, with the continuation starting on the next line.
- **Standard Header Tags**:
  - `Subject`: Login name / identity associated with the key.
  - `Comment`: Human-readable description (commonly wrapped in double quotes by convention, e.g., `Comment: "2048-bit RSA, converted from OpenSSH"`).
  - Private/vendor headers use `x-` prefixes (e.g., `x-command`).
- **Header-to-Body Boundary**: Any line after `BEGIN` that does NOT contain a colon (`:`) and is not a backslash continuation of a previous header begins the Base64 public key body.

## 3. Spec-Gen Invariants and Test Targets (B480)

- **Strict Blob Parsing**: Decoding the Base64 body yields the binary SSH wire public key; the key algorithm is read from inside the decoded blob (NOT from any external header or filename).
- **Parser & Interop Test Targets**:
  1. Verify parser accepts valid `---- BEGIN SSH2 PUBLIC KEY ----` ... `---- END SSH2 PUBLIC KEY ----` files with `LF` and `CRLF` line endings and ignores surrounding prose outside the markers.
  2. Verify backslash (`\`) header line continuation reassembles multi-line `Comment:` values cleanly without retaining the trailing continuation backslash.
  3. Verify serializer wraps all header continuations and Base64 body lines to `<= 72` characters per line.
  4. Verify round-trip conversion between RFC 4716 and OpenSSH single-line format preserves the exact decoded SSH public key wire blob and SHA-256 fingerprint.
- **Primary Source**: J. Galbraith and R. Thayer, *The Secure Shell (SSH) Public Key File Format*, RFC 4716 -- https://www.rfc-editor.org/rfc/rfc4716
