# RFC 9724 -- State of Affairs for Randomized and Changing MAC Addresses

- **RFC**: 9724
- **Title**: State of Affairs for Randomized and Changing Media Access Control (MAC) Addresses
- **Authors**: JC. Zuniga (Cisco), CJ. Bernardos (Ed., UC3M), A. Andersdotter (Safespring AB)
- **Published**: March 2025
- **Category**: Informational
- **Working Group / Area**: IETF MADINAS Working Group / Internet Area (INT)
- **DOI**: https://doi.org/10.17487/RFC9724
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9724/
- **Living Wiki**: https://wiki.ietf.org/en/group/madinas/RFC9724
- **Related Specifications**: IEEE 802c-2017 (SLAP), IEEE 802E-2020, IEEE 802.11aq-2018, IEEE 802.1AEdk-2023, IEEE 802.11bh, IEEE 802.11bi, RFC 4862, RFC 7217, RFC 7844, RFC 8064, RFC 8947, RFC 8948, RFC 8981

## 1. Purpose and Scope

RFC 9724 surveys the privacy motivation, IEEE 802 and IETF standardization landscape, OS implementation practices, and operational network impacts of Randomized and Changing MAC (RCM) addresses. It establishes a shared taxonomy of MAC generation policies so network operators, OS vendors, and standards bodies can reason about privacy vs. network-management trade-offs.

## 2. IEEE 802 MAC Address Structure and Privacy Background

- **48-bit MAC Format**: The least-significant two bits of the first octet control addressing scope:
  - `b0` (I/G bit): `0` = unicast (individual), `1` = multicast (group).
  - `b1` (U/L bit): `0` = globally unique (OUI-assigned), `1` = locally administered (used for randomized MAC addresses).
- **Tracking Vectors**: Passive observers can correlate devices across locations via Wi-Fi Probe Requests (active scanning) and unencrypted L2 headers in data frames.
- **IEEE 802 Standardization**:
  - **IEEE 802c-2017**: Structured Local Address Plan (SLAP) dividing locally administered space into quadrants (ELI, SAI, AAI, Reserved).
  - **IEEE 802E-2020**: Recommended Practice for Privacy Considerations for IEEE 802 Technologies.
  - **IEEE 802.11aq-2018**: Pre-association discovery privacy improvements; **IEEE 802.1AEdk-2023**: MACsec privacy protection.
  - **IEEE 802.11bh**: Mitigating operational repercussions of RCM in enterprise/managed Wi-Fi; **IEEE 802.11bi**: Enhanced MAC privacy mechanisms.
  - **WBA**: Wireless Broadband Alliance guidelines on Wi-Fi identification and onboarding under RCM.

## 3. IETF IPv6 and DHCP Privacy Coordination

Randomizing the L2 MAC address alone is insufficient if L3 or DHCP identifiers remain static or correlate across rotations:

- **SLAAC / IPv6 IIDs**: RFC 4862 originally derived Interface Identifiers (IIDs) from EUI-64 MAC addresses. RFC 8064 deprecated MAC-derived IIDs in favor of **RFC 7217** (stable, semantically opaque per-network IIDs) alongside **RFC 8981** (temporary randomized IIDs).
- **DHCPv6 Link-Layer and SLAP**: RFC 8947 defines DHCPv6 link-layer address assignment; RFC 8948 defines SLAP quadrant selection options.
- **DHCP Anonymity Profiles**: RFC 7844 specifies minimizing identifying DHCP options and synchronizing L2 MAC, IPv6/IPv4 address, and DHCP client identifier / DUID evolution.

## 4. Section 6 -- Taxonomy of MAC Address Generation Policies

RFC 9724 defines six canonical policies governing MAC address scope and rotation lifetime:

| Acronym  | Policy Name               | Scope and Persistence                                                                                                                                  |
| -------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **PVOM** | Per-Vendor OUI MAC        | Factory-burned globally unique OUI address (`b1 = 0`).                                                                                                 |
| **PDGM** | Per-Device Generated MAC  | Locally administered address generated once on first boot and persisted across reboots/networks.                                                       |
| **PBGM** | Per-Boot Generated MAC    | Locally administered address regenerated on each device boot (non-persistent).                                                                         |
| **PNGM** | Per-Network Generated MAC | Locally administered address derived/stored per SSID or network profile.                                                                               |
| **PPGM** | Per-Period Generated MAC  | Locally administered address rotated periodically (e.g., every 12--24 hours); requires reconnect, IEEE 802.1X re-authentication, and fresh DUID/lease. |
| **PSGM** | Per-Session Generated MAC | Locally administered address rotated per connection session (e.g., captive portal or VPN session).                                                     |

## 5. Section 7 -- OS Implementation Practices

Summary of baseline OS behaviors documented in Tables 1 and 2 of RFC 9724 (tracked dynamically on the IETF MADINAS wiki):

- **Android (10+)**: Default PNGM (SSID-bound) that persists across forgetting/re-adding a network; Android 12+ adds non-persistent randomization (re-randomizing after idle/reconnect) for Wi-Fi Suggestion API networks and open non-captive networks.
- **iOS (14+)**: Default per-network randomization (BSSID/network-bound) that resets when a network is forgotten or after extended non-use.
- **Windows 10**: Supports both PNGM (per-network) and daily PPGM (24-hour rotation).
- **Linux (Debian "bookworm" / NetworkManager)**: Supports PNGM, PSGM, and explicit per-SSID configuration profiles.

## 6. Operational Impacts and IANA/Security Considerations

- **Operational Impacts**: MAC-based access control lists (ACLs), captive-portal session persistence, DHCP pool exhaustion under aggressive PPGM/PSGM rotation, parental controls, and troubleshooting telemetry are disrupted when clients rotate MACs frequently without coordinated upper-layer authentication (such as 802.1X/Passpoint).
- **IANA Actions**: None.
- **Security Considerations**: Cross-layer correlation (e.g., rotating MAC while retaining a static DHCP DUID, hostname option, or TLS/application token) undermines RCM privacy; clients SHOULD synchronize L2 and L3/DHCP identifier rotation per RFC 7844.

## 7. Implementation Checklist

1. Set `b0 = 0` (unicast) and `b1 = 1` (locally administered) for all generated randomized MACs, respecting IEEE 802c SLAP quadrants where applicable.
2. Synchronize MAC rotation with DHCP DUID/Client-ID and IPv6 IID regeneration (RFC 7217 / RFC 8981 / RFC 7844).
3. Avoid relying on MAC addresses as durable authentication or authorization identities; prefer 802.1X/EAP or application-layer credentials.
4. Size DHCPv4/DHCPv6 address pools and lease lifetimes to tolerate PPGM/PSGM client churn.
