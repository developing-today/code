# Track D Research Supplement (D901-D903): State of Affairs for Randomized and Changing MAC Addresses (RFC 9724)

- **Batch**: `21513-b681` (`primary-producer-seat`)
- **Track / Items**: Track D (`D901`, `D902`, `D903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9724 - State of Affairs for Randomized and Changing Media Access Control (MAC) Addresses](https://www.rfc-editor.org/info/rfc9724/) (March 2025, Informational, MADINAS WG / INT Area, Authors: JC. Zuniga, CJ. Bernardos (Ed.), A. Andersdotter, DOI: https://doi.org/10.17487/RFC9724)

## 1. D901: Standards Landscape and Cross-Layer Privacy Context

RFC 9724 documents the state of Randomized and Changing MAC (RCM) addresses across IEEE 802, IETF, WBA, and major operating systems, with no new IANA actions.

### Link-Layer Fundamentals and Historical Experiments

- Standard 48-bit IEEE 802 MAC addresses reserve bit 0 (`I/G`, Individual/Group) and bit 1 (`U/L`, Universal/Local); locally administered randomized MACs set `U/L = 1` and `I/G = 0`.
- Unencrypted Wi-Fi Probe Requests and unicast data frames historically enabled passive physical tracking of client devices.
- Field trials at IETF 91/92 and the IEEE 802 Berlin plenary confirmed negligible MAC collision probability under randomization, while demonstrating that uncoordinated upper-layer identifiers (such as persistent DHCP client IDs) immediately defeat link-layer randomization via cross-layer correlation.

### Key IEEE 802 and IETF Specifications

- **IEEE 802c-2017 (SLAP)**: Structured Local Address Plan dividing the local MAC space into quadrants (ELI, SAI, AAI, Reserved) to coexist with random assignment.
- **IEEE 802E-2020**: Recommended Practice for Privacy Considerations for IEEE 802 Technologies.
- **IEEE 802.1AEdk-2023**: MACsec MAC Privacy Protection encapsulating inner frames to conceal addresses on the wire.
- **IEEE 802.11aq-2018, 802.11bh, and 802.11bi**: Pre-association service discovery (802.11aq), mitigation of RCM operational impacts for network operators (802.11bh), and enhanced Wi-Fi MAC privacy mechanisms (802.11bi), complemented by WBA Wi-Fi identification studies.
- **IETF IPv6 & DHCP Privacy Alignment**: RFC 8064 + RFC 7217 (semantically opaque stable IPv6 IIDs), RFC 8981 (temporary SLAAC addresses), RFC 8947 / RFC 8948 (DHCPv6 link-layer address and SLAP quadrant assignment), and RFC 7844 (DHCP anonymity profiles requiring synchronized rotation of L2 MAC, L3 IP, and DHCP identifiers).

## 2. D902: Six-Policy MAC Address Generation Taxonomy

RFC 9724 Section 6 classifies client MAC address policies into six distinct lifecycle models:

| Policy Code | Full Name                 | Generation Scope & Lifecycle Behavior                                                                                                     |
| :---------- | :------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------- |
| **PVOM**    | Per-Vendor OUI MAC        | Factory-burned 24-bit OUI + 24-bit NIC identifier (IEEE 802.15.4 uses 64-bit EUI-64). Static across all networks.                         |
| **PDGM**    | Per-Device Generated MAC  | Randomly generated once at first boot and persisted across reboots and networks.                                                          |
| **PBGM**    | Per-Boot Generated MAC    | Randomly generated on every OS boot; non-persistent across reboots.                                                                       |
| **PNGM**    | Per-Network Generated MAC | Distinct randomized MAC generated per network, indexed by Wi-Fi SSID or wired network hints (LLDP, STP, Router Advertisements).           |
| **PPGM**    | Per-Period Generated MAC  | Rotates on a periodic schedule (typically every ~12 or 24 hours); triggers disconnect/re-authentication and requires a fresh DHCPv6 DUID. |
| **PSGM**    | Per-Session Generated MAC | Generated per logical session (e.g., captive portal or VPN session) without forcing link teardown.                                        |

## 3. D903: Operating System Practices and Operational Limits

### OS Deployment Matrix (RFC 9724 Section 7)

- **Android**: Android 10+ defaults to SSID-bound PNGM that persists even after forgetting a network; Android 12+ adds a non-persistent randomization mode configurable via API or open-network settings.
- **iOS**: iOS 14+ uses BSSID-bound per-network randomization and resets the randomized MAC when the user forgets the network.
- **Windows 10**: Supports per-network randomization (PNGM) as well as daily periodic rotation (PPGM).
- **Linux (Debian bookworm)**: Supports PNGM, PSGM, and explicit per-SSID randomization policies via network management tooling.

### Security Limitations

RFC 9724 Section 9 emphasizes (aligning with IEEE 802E) that MAC address randomization is a necessary baseline against casual link-layer tracking, not a standalone silver bullet. Without synchronized rotation of DHCP options, IPv6 IIDs, DNS/TLS fingerprints, and Wi-Fi Information Element (IE) signatures, sophisticated multi-layer fingerprinting can still correlate a client across MAC changes.
