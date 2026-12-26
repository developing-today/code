# RFC 9813 Living Specification: Operational Considerations for Using TLS-PSKs with RADIUS (BCP 243)

- **Batch / Track**: `21513-b701` / Track B (`B928-B930`)
- **Primary Source**: [RFC 9813](https://www.rfc-editor.org/info/rfc9813/) (BCP 243) -- _Operational Considerations for Using TLS Pre-Shared Keys (TLS-PSKs) with RADIUS_ (IETF Best Current Practice, July 2025; A. DeKok; RADEXT WG, SEC Area; DOI `10.17487/RFC9813`)
- **Applies To**: RADIUS/TLS (RFC 6614) and RADIUS/DTLS (RFC 7360), referencing RFC 9257 (External PSK Guidance), RFC 9258 (TLS 1.3 External PSK Import), RFC 8446 (TLS 1.3), and RFC 9325 (BCP 195)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Operational Rationale

RFC 9813 provides implementation and operational rules for migrating legacy RADIUS/UDP deployments to RADIUS/TLS and RADIUS/DTLS using External TLS Pre-Shared Keys (TLS-PSKs). Because PSKs mirror the symmetric operational model of legacy RADIUS shared secrets without requiring full client-side CA/certificate expiration management, TLS-PSK eases intra-organization migration -- while remaining **NOT RECOMMENDED** across organizational boundaries or with dynamic peer discovery (RFC 7585).

## 2. Normative Requirements for PSKs and Identities

### 2.1 PSK Entropy, Length, and Isolation

1. **Cross-Version Non-Reuse**: Implementations MUST NOT use the same PSK across TLS 1.3 and earlier TLS versions (RFC 8446 Appendix E.7); either provision distinct PSKs, forbid TLS < 1.3, or use RFC 9258 KDF import binding.
2. **Length and Entropy**: Implementations MUST require PSKs of at least **16 octets**, MUST support at least **32 octets**, and SHOULD support **64+ octets** (e.g., to accommodate hex/base32 encodings of 512-bit keys). PSKs MUST be generated from a CSPRNG (administrators SHOULD use >= 24 octets; human passwords are forbidden).
3. **Strict Separation from RADIUS Shared Secrets**: Any RADIUS/UDP or RADIUS/TLS shared secret MUST NOT be reused as a TLS-PSK; implementations MUST reject configs that set both to the same value and label UI/API fields distinctly.
4. **Forward Secrecy & Rotation**: TLS-PSK MUST use ephemeral-DH modes (`psk_dhe_ke` in TLS 1.3; `ECDHE_PSK` in TLS 1.2). Rotating a PSK MUST also rotate its PSK Identity. Dual client/server nodes MUST NOT reuse PSK Identities between incoming and outgoing connections.

### 2.2 PSK Identity Parsing, Filtering, and Resumption Safety

| Control                 | Normative Rule                                                                                                                                                                                                                                                                                 |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Identity Size           | MUST support >= 128 octets; SHOULD reject untrusted external identities above a configured max (128..1024 octets)                                                                                                                                                                              |
| Untrusted Input Defense | Treat incoming PSK Identity as untrusted octets; reject/escape invalid UTF-8, NUL octets, and SQL/LDAP/REST/shell injection characters before lookup                                                                                                                                           |
| Server IP Filtering     | Servers MUST filter incoming connections by allowed source IP ranges BEFORE checking PSK Identity; MUST support multiple PSK Identities behind one NAT IP and roaming clients                                                                                                                  |
| Resumption Separation   | Resumption for TLS-PSK sessions is NOT RECOMMENDED; when both coexist, servers MUST distinguish static external PSK Identities (e.g., UTF-8 NAI) from opaque non-UTF-8 resumption tickets, cap ticket/cache lifetime at <= 604,800 s (7 days), and re-evaluate authorization to prevent TOCTOU |

## 3. Security and Platform Mapping

- **Security**: RADIUS tunnels carry credentials and PII for many users; combining mandatory source-IP allowlists, `psk_dhe_ke` forward secrecy, stale-identity auto-invalidation, and strict single-auth-method per client limits blast radius.
- **Mapping to `developing-today/code`**: Directly applies to PSK-bootstrapped peer links and relay authentication in `id-sync` and `fleet`: enforce CSPRNG >= 16-byte keys, ban secret reuse across protocol layers or TLS versions, sanitize untrusted client identity bytes before database lookup, and disallow silent TOFU acceptance.
