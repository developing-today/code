# RFC 9930: Tunnel Extensible Authentication Protocol (TEAP) Version 1

- **RFC:** [RFC 9930](https://www.rfc-editor.org/info/rfc9930/)
- **DOI:** `10.17487/RFC9930`
- **Status:** Proposed Standard (IETF Standards Track, EMU WG / Security Area)
- **Published:** February 2026
- **Author:** A. DeKok (Ed.)
- **Obsoletes:** RFC 7170
- **Updates:** RFC 9427
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Scope

TEAPv1 (EAP Method Type `55`) is a Standards Track two-phase tunnel-based EAP method that uses TLS 1.2 or TLS 1.3 (TLS 1.0/1.1 deprecated per RFC 8996) to establish a protected tunnel (Phase 1) and then executes zero or more sequential Inner Methods and TLV exchanges inside the tunnel (Phase 2).

RFC 9930 obsoletes RFC 7170 and consolidates all TEAP specifications from RFC 7170 and RFC 9427:

- **TLS 1.3 derivations:** When TLS 1.3 is negotiated, cryptographic derivations from RFC 9427 MUST be used instead of RFC 9930's TLS 1.2 derivations.
- **PAC Deprecated:** Protected Access Credentials (`PAC TLV`, Type 11) are deprecated and their IANA sub-registries closed; session resumption uses TLS `NewSessionTicket` (RFC 9190 / RFC 5077).
- **Inner resumption forbidden (updates RFC 9427):** Implementations MUST NOT permit session resumption for inner EAP methods (such as inner EAP-TLS); resumption must rely on the outer TLS session.

## 2. Two-Phase Protocol Architecture (Sections 2-3)

### 2.1 Phase 1: Tunnel Establishment

- Outer EAP Identity SHOULD be an anonymous NAI (RFC 7542).
- Server initiates with TEAP/Start (`S=1`, `Ver=1`, optional `Authority-ID` Outer TLV). Outer TLVs (`Authority-ID`, `Identity-Type`, `Vendor-Specific`) MUST be optional and are permitted ONLY in the first server-to-peer and first peer-to-server messages.
- Mandatory-to-implement TLS 1.2 cipher suites: `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` and `TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256` (plus RFC 9325 Sec 4.2 for TLS 1.2 and RFC 8446 Sec 9.1 for TLS 1.3). Null-confidentiality cipher suites MUST NOT be used; TLS-PSK is NOT RECOMMENDED; TLS renegotiation indication (RFC 5746) MUST be supported; TLS restarts MUST NOT be permitted.
- Server certificates MUST include `subjectAltName` with `dnsName` (FQDN); `CN=` in `SubjectDN` is deprecated/forbidden per RFC 9525.
- With TLS 1.3, sending client certificates in Phase 1 is RECOMMENDED to reduce round trips. If the server agrees to resume a session, Phase 2 is bypassed.

### 2.2 Phase 2: Tunneled Authentication and Protected Termination

- Runs immediately after a full Phase 1 handshake, even if mutual auth occurred in Phase 1.
- Implementations MUST support at least two sequential Inner Methods (e.g., machine + user auth in any order). Parallel Inner Methods are prohibited; tunneled EAP methods (PEAP, EAP-TTLS, EAP-FAST) MUST NOT be used as inner methods.
- **Inner EAP (`EAP-Payload TLV`):** Each inner EAP run uses an independent EAP state machine starting with `EAP-Request/Identity`, but NEVER ends with inner EAP Success/Failure -- completion is signaled via `Intermediate-Result TLV` + `Crypto-Binding TLV`.
- **EAP-MSCHAPv2 (Section 3.6.4):** MUST use the `EAP-FAST-MSCHAPv2` variant (RFC 5422 Sec 3.2.3, swapping the first and second 16 octets of MSK).
- **Protected Termination (Section 3.6.6):** A successful Phase 2 MUST end with validated `Crypto-Binding TLV` and `Result TLV` (Success) before the server tears down TLS and sends cleartext `EAP-Success`. Peers MUST silently discard cleartext `EAP-Success`/`EAP-Failure` that precedes or disagrees with protected termination.
- **Services (Section 3.11):** Supports in-tunnel certificate provisioning via `PKCS#10` / `PKCS#7` TLVs (Simple PKI, RFC 5272, with optional base64 `tls-unique` in `challengePassword`), `CSR-Attributes` (binary DER per RFC 9908), `Trusted-Server-Root`, and EAP Channel Binding (RFC 6677).

## 3. Packet Format and TLV Registry (Sections 4, 7)

- **Header:** `Code` (1=Req, 2=Resp), `Identifier`, `Length`, `Type=55`, 5-bit `Flags` (`L M S O R`), 3-bit `Ver` (`001`), optional 4-octet `Message Length` (`L=1`), optional 4-octet `Outer TLV Length` (`O=1`), `TLS Data`, `Outer TLVs`.
- **General TLV:** 1-bit `M` (Mandatory), 1-bit `R` (0), 14-bit `TLV Type`, 16-bit `Length`, `Value`.
- **Mandatory-to-support TLVs:** `Authority-ID` (1), `Identity-Type` (2: 1=User, 2=Machine), `Result` (3: 1=Success, 2=Failure), `NAK` (4), `Error` (5), `Request-Action` (8), `EAP-Payload` (9), `Intermediate-Result` (10), `Crypto-Binding` (12, length 76: Version=1, Received-Ver=1, 4-bit Flags [1=EMSK, 2=MSK, 3=Both], 4-bit Sub-Type [0=Req, 1=Resp], 32-octet Nonce [LSB 0 in Req, 1 in Resp], 20-octet EMSK Compound MAC, 20-octet MSK Compound MAC), `Basic-Password-Auth-Req` (13), `Basic-Password-Auth-Resp` (14).
- **New TLVs registered in RFC 9930 (Section 7.1):** `CSR-Attributes TLV` (`18`), `Identity-Hint TLV` (`19`).
- **New Error Codes (Section 7.2):** `1032` (Inner Method not supported), `2003-2009` (Crypto-Binding validation and EMSK/MSK Compound MAC fatal errors).
- **Strict TLV processing order (Section 4.3):** (1) Crypto-Binding -> (2) Intermediate-Result -> (3) Result / Request-Action -> (4) Identity-Type -> (5) EAP-Payload / Basic-Password-Auth-Req -> (6) Other TLVs.

## 4. Interoperability Limitations and Key Derivation (Sections 5-6)

- **Documented TEAPv1 Interop Subset (Section 5.1):** Known interoperable single inner methods are `EAP-MSCHAPv2` (EAP-FAST-MSCHAPv2 variant) and `EAP-TLS`. Known interoperable pairs are `EAP-MSCHAPv2 -> EAP-MSCHAPv2` and `EAP-TLS -> EAP-MSCHAPv2` (plus `EAP-MSCHAPv2 -> EAP-TLS` and `EAP-TLS -> EAP-TLS` only if both sides ignore the EMSK Compound MAC). Full fixes are deferred to a future TEAPv2.
- **TLS 1.2 Key Hierarchy (Section 6):**
  - `session_key_seed = TLS-Exporter("EXPORTER: teap session key seed", "", 40)`
  - `S-IMCK[0] = session_key_seed`
  - `IMSK[j]`: first 32 octets of `TLS-PRF(EMSK[j], "TEAPbindkey@ietf.org", 0x00 | 0x00 | 0x40)` if EMSK used; else first 32 octets of MSK (zero-padded); else 32 zero octets.
  - `IMCK[j] = first 60 octets of TLS-PRF(S-IMCK[j-1], "Inner Methods Compound Keys", IMSK[j])` -> `S-IMCK[j]` (first 40 octets) + `CMK[j]` (last 20 octets).
  - `Compound MAC = first 20 octets of MAC(CMK[n], BUFFER)` over zeroed Crypto-Binding TLV + EAP Type (`0x37`) + Server Outer TLVs + Peer Outer TLVs.
  - Final 64-octet `MSK` (`"Session Key Generating Function"`) and `EMSK` (`"Extended Session Key Generating Function"`) derived from `S-IMCK[n]` (selecting `S-IMCK_EMSK[n]` if EMSK Compound MAC was included, else `S-IMCK_MSK[n]`).
- **Security Guidance (Sections 6.2.3, 8):** Order EMSK-deriving inner methods first; avoid separating Phase 1 and Phase 2 servers; scrub cleartext passwords from memory; guard against bid-down attacks via `Received-Ver` in Crypto-Binding.
