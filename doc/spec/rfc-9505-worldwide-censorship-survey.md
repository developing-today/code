# RFC 9505: A Survey of Worldwide Censorship Techniques

- **RFC**: [RFC 9505](https://www.rfc-editor.org/info/rfc9505/)
- **Title**: A Survey of Worldwide Censorship Techniques
- **Published**: November 2023
- **Status**: Informational (IRTF Consensus Document)
- **Stream / Research Group**: IRTF / Privacy Enhancements and Assessments Research Group (PEARG)
- **Authors**: J. L. Hall, M. D. Aaron, A. Andersdotter, B. Jones, N. Feamster, M. Knodel
- **DOI**: `10.17487/RFC9505`

## 1. Scope and Purpose

RFC 9505 provides a structured technical and operational taxonomy of Internet censorship techniques documented in peer-reviewed measurement studies and open literature. Produced by the IRTF Privacy Enhancements and Assessments Research Group (PEARG), its goal is to give protocol designers, network operators, and measurement researchers a shared vocabulary for reasoning about threat models, points of network control, and protocol-layer resilience (such as DNS encryption, TLS metadata protection, and transport-layer defenses).

## 2. Three-Stage Censorship Taxonomy

RFC 9505 models network censorship as a three-stage pipeline:

1. **Prescription**: Deciding what content, services, or protocols to restrict. Prescriptions rely on curated blocklists (keywords, domain names, URLs, IP addresses, or protocol signatures), perceptual hash databases for images and video, or automated real-time heuristics and machine-learning classifiers.
2. **Identification**: Detecting targeted traffic or content in transit or at rest using packet metadata, application headers, cryptographic handshakes, or active probing.
3. **Interference**: Disrupting, degrading, altering, or removing access to identified traffic or content through technical network mechanisms or non-technical legal and administrative measures.

## 3. Points of Control

RFC 9505 catalogues the architectural vantage points where identification and interference occur:

- **Internet Backbone and IXPs**: National gateways, submarine cable landings, and large exchange points with visibility into cross-border transit traffic.
- **Internet Service Providers (ISPs)**: Access and transit networks controlling subscriber routing, default recursive DNS resolvers, and middleboxes.
- **Institutions**: Enterprise, campus, and library networks operating local firewalls and web proxies.
- **Content Delivery Networks (CDNs)**: Edge caches and reverse proxies terminating TLS and serving multi-tenant domains.
- **Certificate Authorities (CAs), PKI, and RIRs/ROAs**: Trust anchors and routing registries capable of misissuing certificates or altering address allocation and RPKI state.
- **Services and Content Sites**: Platforms and publishers implementing geo-blocking, account suspension, or content filtering at the origin.
- **Personal Devices**: Endpoint software, mobile OS stores, and pre-installed filtering agents.

## 4. Technical Identification Techniques

### 4.1 Application-Layer Identification

- **HTTP Inspection**: Matching plaintext HTTP request headers (such as `Host`, URI paths, and methods) and HTTP response headers or body content.
- **TLS Metadata Inspection**: Inspecting unencrypted Server Name Indication (SNI) in TLS ClientHello messages, as well as server certificates in TLS 1.2 handshakes. RFC 9505 notes protocol mitigations such as Encrypted SNI (ESNI), Encrypted Client Hello (ECH), omitting SNI, and domain fronting (where outer TLS SNI differs from inner HTTP `Host`).
- **Deep Packet Inspection (DPI) and Fingerprinting**: Inspecting payload patterns and statistical or structural TLS ClientHello fingerprints across middleboxes.
- **Instrumenting Content Distributors**: Requiring platforms or intermediaries to report or classify hosted items directly.

### 4.2 Transport-Layer and Protocol Identification

- **Shallow Header Inspection**: Filtering on IP addresses, prefixes, and TCP/UDP port numbers.
- **Protocol Identification and Active Probing**: Identifying circumvention or encrypted-tunnel protocols passively and confirming server behavior by sending follow-up probes to suspected endpoints.
- **Protocol Allowlisting**: Permitting only a narrow set of recognized protocols (such as standard HTTP/HTTPS or DNS) and dropping unrecognized traffic.

### 4.3 Residual Censorship

After a trigger condition is detected on a flow, stateful middleboxes may temporarily block subsequent packets matching a flow tuple even if those follow-up packets contain no trigger payload:

- **2-tuple**: Blocks traffic between `(source IP, destination IP)`.
- **3-tuple**: Blocks traffic matching `(source IP, destination IP, destination port)`.
- **4-tuple**: Blocks traffic matching `(source IP, source port, destination IP, destination port)`.

## 5. Technical Interference Techniques

| Layer             | Mechanism                                                                                                                                             | Protocol / Resilience Context                                                          |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| Application (DNS) | On-path DNS mangling, off-path cache poisoning, recursive-resolver DNS lying                                                                          | Mitigated by DoH (RFC 8484), DoT (RFC 7858), and DNSSEC validation                     |
| Transport         | Performance degradation / throttling, selective packet dropping (including QUIC), TCP RST injection (on-path, MOTS, blind in-window RST per RFC 9293) | QUIC mitigates spoofed resets via authenticated stateless reset tokens (RFC 9000)      |
| Routing           | BGP prefix withdrawal, network disconnection, adversarial BGP hijacking                                                                               | Mitigated partially by RPKI route origin validation and multi-homing                   |
| Multi-Layer       | Volumetric/application DDoS flooding, on-path MITM JavaScript injection, layered censorship in depth                                                  | Requires end-to-end encryption, authenticated transports, and redundant infrastructure |

## 6. Non-Technical Interference

RFC 9505 also documents non-technical mechanisms that operate outside packet-level filtering:

- **Manual Filtering**: Human review and removal of content or accounts.
- **Self-Censorship**: Chilling effects induced by legal, financial, or social liability.
- **Server Takedown**: Physical seizure or hosting termination of origin servers.
- **Notice and Takedown**: Statutory removal regimes such as DMCA Section 512 and EU Right to Be Forgotten (RTBF) procedures.
- **Domain Name Seizures**: Registry- or registrar-level transfer or suspension of DNS domains.

## 7. Future Research Directions, IANA, and Security Considerations

- **Future Work**: Developing systematic maturity models for censors and standardizing evaluation criteria for pluggable transports and protocol obfuscation.
- **IANA Considerations**: RFC 9505 has no IANA actions.
- **Security Considerations**: As an informational survey of published literature, RFC 9505 introduces no new protocol security mechanisms; it emphasizes that unencrypted metadata (DNS queries, TLS SNI, plaintext headers) and unauthenticated control signals (TCP RST, unsigned BGP) remain primary leverage points for network interference.

## 8. References

- [RFC 9505](https://www.rfc-editor.org/info/rfc9505/): A Survey of Worldwide Censorship Techniques
- RFC 7858: Specification for DNS over Transport Layer Security (TLS)
- RFC 8484: DNS Queries over HTTPS (DoH)
- RFC 9000: QUIC: A UDP-Based Multiplexed and Secure Transport
- RFC 9293: Transmission Control Protocol (TCP)
