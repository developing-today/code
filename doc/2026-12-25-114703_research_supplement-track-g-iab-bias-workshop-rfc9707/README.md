# Track G Research Supplement: IAB Workshop on Barriers to Internet Access of Services (RFC 9707)

- **Batch**: `21513-b677`
- **Track & Items**: Track G (`G895-G897`)
- **Primary Source**: [RFC 9707: Report from the IAB Workshop on Barriers to Internet Access of Services (BIAS)](https://www.rfc-editor.org/info/rfc9707/)
- **DOI**: `https://doi.org/10.17487/RFC9707`
- **Metadata**: February 2025, Informational, IAB Stream, Authors: M. Kuehlewind, D. Dhody, M. Knodel
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9707 summarizes the Internet Architecture Board (IAB) online workshop on Barriers to Internet Access of Services (BIAS), held January 15-17, 2024 (19 submitted position papers, 12 published papers, and 2 invited talks). The workshop examined architectural, economic, operational, and policy barriers that prevent end users from reaching Internet services equally -- organized across three core sessions covering Community Networks, the Digital Divide, and Censorship & Circumvention.

## 2. Session 1: Community Networks and Access Infrastructure (Section 2.1)

- **Manageability and QoE Gaps**: Self-organized community networks (building on RFC 7962 and operational deployments such as `guifi.net`) face persistent tooling, monitoring, and Quality of Experience (QoE) manageability gaps compared to commercial ISPs.
- **Transit Economics and CDN Access**: Prohibitive regional IP transit costs restrict local reachability; initiatives such as Project PANGEA explore at-cost CDN and transit access models for underserved networks.
- **Non-Terrestrial Networks (NTNs) and Spectrum**: Low Earth Orbit (LEO) satellite links exhibit distinct latency/handover performance and management gaps, while unlicensed 6 GHz C-band spectrum faces regulatory contention against licensed 5G IMT allocations.

## 3. Session 2: Digital Divide, Localization, and Affordability (Section 2.2)

- **DNS Dependency Disparities**: Empirical measurements (Holz) highlighted asymmetric DNS and third-party infrastructure dependencies on Australian government websites affecting Indigenous communities.
- **Universal Acceptance (UA)**: Support for roughly 150 Internationalized Domain Names (IDNs) and multilingual email addresses remains blocked primarily by incomplete application-layer software validation rather than core DNS standards (Hussain / ICANN).
- **Web Bloat and Data Fairness**: Research (Habib, ACM SIGCOMM '23) linked rising web page byte weights to affordability and fairness metrics grounded in regional mobile data pricing and income levels.

## 4. Session 3: Censorship, Filtering Transparency, and Circumvention (Section 2.3)

- **Regional Blocking Measurements**: OONI and iMAP datasets confirmed active blocking across 10 Asian countries via DNS tampering (returning chosen/bogon IPs or NXDOMAIN) and HTTP/TLS SNI tampering.
- **ISP Implementation Divergence**: Measurements across 4,379 blocked sites in India showed that 6 major ISPs (covering 98.82% of subscribers) individually blocked between 1,892 and 3,721 sites, with only 1,115 sites (27.64%) blocked uniformly across all six. Additional country analyses examined Pakistan's IXP/Web Monitoring System, Indonesia's discretionary ISP blocking, and Russia's 2022 Roskomnadzor surge (>3,500 "Unknown body" orders alongside off-list blocks).
- **Middlebox Fingerprinting & VPN Risks**: HTTP/TLS traceroute and fuzzing techniques (Wang) can fingerprint commercial censorship appliances. Conversely, commercial VPN studies (Ramesh) documented IPv6 leakage, non-browser traffic leaks, tunnel-failure leaks, and jurisdictional logging mandates.

## 5. Workshop Takeaways and IETF/IRTF Follow-Up Routing (Section 2.4)

- **Actionable Priorities**: Improve Community Network manageability and operational best practices; advance digital inclusion, lightweight web delivery, and Universal Acceptance in application libraries; strengthen transport/DNS privacy protocols; and standardize filtering transparency and blocklist auditing.
- **Standards Routing**: Follow-up research and standardization items were directed to IRTF research groups (**GAIA**, **HRPC**, **PEARG**, **MAPRG**) and IETF operations (**OPSAWG**).

## 6. Engineering Relevance for `developing-today/code`

- **Universal Acceptance & IDN Validation (`G895`)**: Reinforces avoiding ASCII-only regex checks on domain names and email addresses in user-facing forms and identity systems.
- **Bandwidth-Conscious Web Delivery (`G896`)**: Web bloat affordability metrics support keeping payload budgets lean and minimizing third-party DNS/asset chains in public portals.
- **Privacy & Leak-Free Tunneling (`G897`)**: Highlights IPv6 leak prevention, fail-closed tunnel handling, and transparent diagnostics when building or auditing VPN and encrypted-transport tooling.
