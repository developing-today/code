# Research Supplement: RFC 8945 -- Secret Key Transaction Authentication for DNS (TSIG) (E619-E621)

- **Batch / Track**: `21513-b467` / Track E (`E619-E621`)
- **Primary Sources**:
  - IETF RFC 8945: Secret Key Transaction Authentication for DNS (TSIG) (`https://www.rfc-editor.org/info/rfc8945/`)
  - IANA Registry: Secret Key Transaction Authentication for DNS (TSIG) Algorithm Names (`https://www.iana.org/assignments/tsig-algorithm-names`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 8945 (November 2020) specifies **TSIG** (Secret Key Transaction Authentication for DNS), obsoleting RFC 2845 and RFC 4635. TSIG provides **hop-by-hop transaction authentication and message integrity** between two DNS endpoints sharing a symmetric secret key (for example, recursive-to-authoritative queries, primary-to-secondary AXFR/IXFR transfers, and dynamic DNS UPDATE messages).

Key architectural boundary:

- TSIG keys are associated with **DNS servers and resolvers**, not DNS zones.
- TSIG does **not** provide end-to-end zone data origin authentication or denial of existence (which are DNSSEC responsibilities under RFC 4034 / RFC 4035).

## 2. TSIG Resource Record and Algorithm Registry

A TSIG meta-RR (`TYPE = 250`, `CLASS = ANY`, `TTL = 0`) is placed as the **last record in the Additional section** of a DNS message. Algorithm names are text strings encoded with DNS domain-name syntax and compared case-insensitively.

Standardized HMAC algorithms registered under RFC 8945 / RFC 4868 in the IANA TSIG Algorithm Names registry include:

- `hmac-sha256`, `hmac-sha384`, `hmac-sha512` (full-length HMACs)
- `hmac-sha256-128`, `hmac-sha384-192`, `hmac-sha512-256` (truncated variants)

New algorithm assignments require **IETF Review** per RFC 8126.

## 3. Replay Protection (Time Signed and Fudge)

Every TSIG record carries:

- **Time Signed**: 48-bit unsigned seconds since the Unix epoch.
- **Fudge**: 16-bit unsigned seconds of acceptable clock skew around `Time Signed`.

Verification fails if the receiver's current time lies outside `[Time Signed - Fudge, Time Signed + Fudge]`. When returning a `BADTIME` error response, the server sets the `Fudge` field to the fudge value received from the client and includes its own current time in `Other Data` so the client can diagnose clock skew without triggering a secondary `BADTIME` verification failure.

## 4. TSIG Extended RCODEs

RFC 8945 defines specific TSIG error values carried in the TSIG RR `Error` field (extended RCODEs):

| Code | Mnemonic   | Meaning                                                 |
| ---- | ---------- | ------------------------------------------------------- |
| `16` | `BADSIG`   | TSIG signature verification failed                      |
| `17` | `BADKEY`   | Key name or algorithm is unrecognized                   |
| `18` | `BADTIME`  | Signature timestamp is outside the allowed fudge window |
| `22` | `BADTRUNC` | MAC truncation length violates policy or minimum bounds |

In queries, the `Error` field MUST be sent as zero and ignored on receipt.

## 5. Specification and Design Implications for `developing-today/code`

1. **Transport vs. Origin Authentication**: Specifications should distinguish symmetric hop-by-hop MACs (TSIG-style) from public-key object signatures (DNSSEC/SIG(0)-style) and note key-distribution assumptions.
2. **Bounded Clock-Skew Windows**: Replay-resistant MAC protocols need explicit `Time Signed` + `Fudge` tolerances and safe error-signaling paths when clocks diverge.
3. **Strict Trailing-Record Parsing**: Message framers authenticating an entire wire payload must strip and restore the trailing auth record and header counts deterministically prior to MAC computation.
