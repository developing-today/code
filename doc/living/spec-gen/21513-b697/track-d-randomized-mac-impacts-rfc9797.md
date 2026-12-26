# RFC 9797 -- Randomized and Changing MAC Addresses: Context, Network Impacts, and Use Cases

- **Batch / Track**: `21513-b697` / Track D (`D922-D924`)
- **Primary Source**: [RFC 9797](https://www.rfc-editor.org/info/rfc9797/) (J. Henry, Y. Lee; MADINAS WG; June 2025; Informational; DOI: `https://doi.org/10.17487/RFC9797`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Taxonomy, Addressing Semantics, and Actor Model (D922)

RFC 9797 analyzes the operational and privacy consequences of Randomized and Changing Media Access Control (RCM) addresses across IEEE 802 and IEEE 802.11 networks.

- **Device Classes**: Distinguishes **Shared Service Devices** (multi-user or infrastructure endpoints where MAC stability aids administration) from **Personal Devices** (smartphones, laptops, wearables strongly correlated with an individual).
- **Identifier Sensitivity**: Separates Personally Identifiable Information (PII) from Personally Correlatable Information (PCI), noting that persistent MAC addresses act as linkable PCI across networks.
- **U/L Bit Semantics**: Bit 1 of octet 0 in IEEE 802 MAC addresses indicates universal (`0`, OUI-assigned) versus locally administered (`1`, used by RCM schemes).
- **Five Human-Related Actor Classes**:
  1. Over-the-Air (OTA) passive wireless observers.
  2. Wireless access network operators (AP/controller administrators).
  3. Network access providers (ISPs, enterprise/campus operators).
  4. Internal wired observers (OTWi) within the local broadcast or switched domain.
  5. External wired observers (OTWe) beyond the local access boundary.

## 2. Trust Degrees and Deployment Environments (D923)

RFC 9797 defines three degrees of trust between a station and a network -- **Full trust**, **Selective trust** (pseudo-persistent per SSID, BSSID, or time window), and **Zero trust** -- and maps them across five canonical environments (Table 1):

| Environment                        | Trust Degree | Operator     | Complexity | Impact Severity |
| ---------------------------------- | ------------ | ------------ | ---------- | --------------- |
| (A) Residential under user control | Full         | User         | Simple     | Low             |
| (B) Managed residential            | Selective    | IT / Managed | Medium     | Medium          |
| (C) Public guest networks          | Zero         | ISP / Venue  | Simple     | Low             |
| (D) Enterprise BYOD                | Selective    | IT           | Complex    | High            |
| (E) Managed enterprise             | Full         | IT           | Complex    | High            |

### Network Service Impacts

- **Wi-Fi Association & Security**: Rotating a MAC breaks AP/controller session context and invalidates WPA2/WPA3 pairwise keys. IEEE 802.11bh prohibits mid-association MAC changes.
- **L2 Switch Forwarding Tables**: Frequent MAC rotation (for example, faster than the 300-second default Linux bridge/switch idle timeout) can exhaust L2 MAC caches and trigger flooding or denial of service.
- **802.1X / AAA & Quarantine**: MAC changes re-trigger port blocking and EAP authentication, and can bypass MAC-keyed enterprise quarantine or parental-control policies.
- **IPv4 DHCP & IPv6 SLAAC/NDP**: Rapid MAC churn exhausts DHCPv4 address pools even with release hold timers, and leaves stale ARP/RARP/NDP neighbor mappings. Clients MUST avoid changing their MAC address while retaining the same IPv6/IPv4 address.
- **Diagnostics & IoT**: RCM complicates IT support ticket correlation and disrupts MAC-anchored IoT ranging or onboarding workflows.

## 3. Mitigation Frameworks and Operational Checklist (D924)

1. **Higher-Layer Identity (Appendix A)**: Decouple policy enforcement from MAC addresses using 802.1X + WPA2/WPA3 or WBA OpenRoaming (federated relay with RADSEC per RFC 6614 and Chargeable-User-Identity privacy).
2. **Side-Channel Leak Prevention**: Pair MAC randomization with suppression of correlatable upper-layer identifiers such as DHCP option 012 (hostname) to avoid trivial re-linking.
3. **Pool Sizing and Timeout Hygiene**: Tune DHCPv4 lease lifetimes, switch MAC aging timers, and NDP cache eviction thresholds for high-churn guest and BYOD SSIDs.
4. **IANA Considerations**: RFC 9797 introduces no IANA registry actions.
