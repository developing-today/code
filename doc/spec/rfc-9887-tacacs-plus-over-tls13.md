# RFC 9887: Terminal Access Controller Access-Control System Plus (TACACS+) over TLS 1.3

- **Identifier:** RFC 9887
- **Status:** Proposed Standard (Updates RFC 8907)
- **Published:** December 2025
- **Working Group / Area:** OPSAWG / Operations and Management Area (OPS)
- **Authors:** T. Dahm, J. Heasley, D.C. Medway Gash, A. Ota
- **DOI:** `10.17487/RFC9887`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9887/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9887 updates the TACACS+ device-administration AAA protocol (RFC 8907) to mandate Transport Layer Security (TLS) 1.3 (RFC 8446) for transport confidentiality, integrity, and mutual peer authentication, and formally obsoletes the weak MD5-based packet obfuscation mechanism in RFC 8907 Section 4.5.

## 2. Transport Separation and Connection Lifecycle

- **Dedicated Well-Known Port:** TLS TACACS+ uses TCP port `300` (service name `tacacss`), strictly separated from legacy non-TLS TACACS+ on TCP port `49`. In-band connection upgrades (such as STARTTLS) MUST NOT be used.
- **Immediate TLS 1.3 Handshake:** Upon TCP connect, the client MUST immediately initiate a TLS handshake before transmitting any TACACS+ bytes. Minimum version is **TLS 1.3** (RFC 8446); earlier TLS versions MUST NOT be used.
- **No Failback / No Mixed Server Ports:** TLS TACACS+ servers MUST NOT accept non-TLS connections, and clients MUST NOT fail back to non-TLS if a TLS connection fails (even during migration). Deploying TLS and non-TLS servers on the same host is NOT RECOMMENDED.
- **No 0-RTT Early Data:** Clients MUST NOT send TLS 1.3 0-RTT early data, peers MUST NOT include the `early_data` extension, and servers MUST abruptly disconnect any client that sends early data.
- **Session Persistence:** Non-Single-Connection-Mode sessions close TCP upon TACACS+ session completion; Single Connection Mode sessions may persist until inactivity timeout.

## 3. Mutual Authentication and Identity Verification

- **Mandatory Certificate-Based Mutual Authentication:** Implementations MUST support X.509 certificate-based mutual authentication following RFC 5280 Section 6 path validation (including revocation checking via OCSP/AIA and local chain bundles for CA-isolated environments) and BCP 195 cipher guidance (TLS 1.3 mandatory cipher suites per RFC 8446 Section 9.1). TLS Cached Information Extension (RFC 7924) SHOULD be supported.
- **Server Identity Validation:** Clients MUST follow RFC 9525 using `DNS-ID`, `IP-ID`, or `SRV-ID` (`URI-ID` is not used). Wildcards MUST follow RFC 9525 Section 6.3/7.1 and SHOULD be restricted to a TACACS+-dedicated subdomain. Clients MUST support configurable TLS SNI (`server_name`, RFC 6066) separate from the TCP target IP/hostname.
- **Client Identity Validation:** Servers MUST support configurable client identity matching via either network-address validation (RFC 5425 Section 5.2) or `subjectAltName` (`dNSName` and `iPAddress` MUST be supported).
- **Optional Alternatives:** External PSKs (RFC 8446 / RFC 9257; minimum 16-octet PSK and 16-octet identity; MUST NOT reuse legacy TACACS+ obfuscation shared secrets) and Raw Public Keys (RFC 7250) MAY be supported.
- **TLS Resumption:** Supported with single-use tickets, configurable `ticket_lifetime` (including `0`), client-tracking prevention (RFC 8446 Appendix C.4), and certificate revocation checks on resumption.

## 4. Obsolescence of TACACS+ Obfuscation

- Peers MUST NOT apply RFC 8907 obfuscation over TLS.
- Every TACACS+ packet over TLS MUST set `TAC_PLUS_UNENCRYPTED_FLAG = 1`.
- A TLS TACACS+ server receiving a packet with `TAC_PLUS_UNENCRYPTED_FLAG != 1` MUST return the appropriate status error (`TAC_PLUS_AUTHEN_STATUS_ERROR`, `TAC_PLUS_AUTHOR_STATUS_ERROR`, or `TAC_PLUS_ACCT_STATUS_ERROR`) with `TAC_PLUS_UNENCRYPTED_FLAG = 1` and terminate the session.
- A client receiving a packet with `TAC_PLUS_UNENCRYPTED_FLAG != 1` MUST terminate the session and SHOULD log the error.

## 5. Operational, Migration, and IANA Considerations

- **Migration:** Mixed TLS/non-TLS migration windows remain vulnerable to downgrade attacks and should be minimized; legacy non-TLS clients should be isolated onto separate non-TLS servers.
- **SNI Privacy:** Operators should account for cleartext SNI exposure in TLS ClientHello.
- **IANA:** Assigned TCP port `300`, service name `tacacss` ("TLS Secure Login Host Protocol (TACACSS)"), in the Service Name and Transport Protocol Port Number Registry.
