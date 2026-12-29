# Research Supplement: RFC 7672 -- SMTP Security via Opportunistic DANE TLS

- **Batch / Seat**: `21513-b451` (`offset-producer-seat`)
- **Cells**: `E598-E600` (Track E -- DNS & DNSSEC Specifications)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 7672: SMTP Security via Opportunistic DNS-Based Authentication of Named Entities (DANE) Transport Layer Security (TLS)](https://www.rfc-editor.org/info/rfc7672/) (V. Dukhovni, W. Hardaker, October 2015, Standards Track)

## 1. Threat Model & Why Plain STARTTLS Falls Short

Pre-DANE opportunistic SMTP over `STARTTLS` protects only against passive eavesdropping:

- **Active downgrade**: An on-path attacker can strip the `STARTTLS` EHLO advertisement and force cleartext delivery without triggering a TLS error.
- **Insecure MX indirection**: Without DNSSEC, DNS `MX` lookups can be spoofed or cache-poisoned to redirect mail to an attacker-controlled host, defeating certificate hostname verification.
- **Public CA mismatch**: Many SMTP MTAs run self-signed or private-CA certificates, while trusting hundreds of public CAs exposes every destination domain to compromise of any single CA.

## 2. Opportunistic DANE TLS Discovery & Verification

RFC 7672 combines DNSSEC-validated `MX` resolution with DANE `TLSA` records (RFC 6698 / RFC 7671):

1. **DNSSEC-Dependent Discovery**:
   - The sending MTA performs DNSSEC-validated `MX` and `TLSA` lookups (`_25._tcp.<mx-host>`).
   - If the DNSSEC response is `bogus`, delivery MUST NOT silently downgrade to unauthenticated cleartext; temporary deferral is required.
   - If the response is `insecure` (no DNSSEC chain of trust), DANE does not apply and the MTA falls back to unauthenticated opportunistic TLS.
2. **Authenticated TLS Enforcement**:
   - When usable DNSSEC-validated `TLSA` records exist, the sending MTA MUST require TLS (`STARTTLS`) and authenticate the peer certificate against the published `TLSA` bindings (typically `DANE-EE(3)` or `DANE-TA(2)`).
   - Shared trust anchors (`DANE-TA`) or pinned end-entity keys (`DANE-EE`) allow reliable authentication without relying on public Web PKI CAs.

## 3. Engineering Takeaways for `developing-today/code`

- Treat **downgrade resistance** as a discovery-layer problem, not only a transport-layer problem: authenticated metadata (like DNSSEC-signed `MX` + `TLSA`) is required to prevent stripping attacks before a handshake begins.
- Distinguish clearly between `bogus` (fail closed / defer) and `insecure` (explicit policy fallback) states in any cryptographic verification pipeline.
