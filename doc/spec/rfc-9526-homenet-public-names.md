# RFC 9526: Simple Provisioning of Public Names for Residential Networks

- **RFC:** [RFC 9526](https://www.rfc-editor.org/info/rfc9526/)
- **DOI:** `10.17487/RFC9526`
- **Status:** Experimental (HOMENET Working Group, Internet Area)
- **Published:** January 2024
- **Authors:** D. Migault, R. Weber, M. Richardson, R. Hunter
- **Scope:** Specifies how a Homenet Naming Authority (HNA) publishes a Public Homenet Zone by outsourcing authoritative Internet DNS service to a DNS Outsourcing Infrastructure (DOI) via a Distribution Manager (DM).

## 1. Architecture and Roles

Home networks using IPv6 Global Unicast Addresses (GUAs) face human-usability and renumbering challenges when exposing devices or services to the Internet. RFC 9526 separates zone authoring from Internet-facing authoritative DNS hosting:

- **Homenet Naming Authority (HNA):** Typically colocated on the residential CPE router; builds and DNSSEC-signs the Public Homenet Zone (`myhome.example`) and optional Public Homenet Reverse Zone, acting as a hidden primary (stealth server, RFC 8499). Private zones (`.home.arpa` per RFC 8375, `.local`) remain strictly local and are never published to the DOI.
- **DNS Outsourcing Infrastructure (DOI):** Cloud-scale infrastructure composed of a **Distribution Manager (DM)** (hidden secondary) and **Public Authoritative Servers** (visible secondaries) that answer Internet DNS queries, shielding the HNA from Internet query load and UDP reflection/DDoS attacks.
- **Address Selection:** GUAs are the default published addresses. Link-Local Addresses (LLAs) SHOULD be omitted. IPv6 ULAs (RFC 4193) and private IPv4 addresses (RFC 1918) are only useful when paired with a VPN and may trigger DNS rebind filtering.

## 2. Distribution Manager Communication Channels

All HNA-DM exchanges use DNS over mutually authenticated TLS 1.3 (RFC 8446 / RFC 7858 / RFC 9103) with X.509 certificates (HNA validates the DM certificate via DNS-ID per RFC 9525; TLS session tickets per RFC 8446 Section 4.6.1 are RECOMMENDED).

| Channel                                    | Initiator -> Server                | Default Port                     | Purpose                                                                                                                                                                                   |
| ------------------------------------------ | ---------------------------------- | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **DM Control Channel** (Section 6)         | HNA -> DM                          | TCP 853 (DoT)                    | Fetch zone template (`AXFR`), submit parent `DS` RRset (`DNS UPDATE`), configure Synchronization Channel IP (`DNS UPDATE`), send `DNS NOTIFY`, or delete delegation (`DNS UPDATE Delete`) |
| **DM Synchronization Channel** (Section 7) | DM -> HNA                          | TCP 853 (XFR-over-TLS, RFC 9103) | Synchronize signed Public Homenet Zone from HNA (primary) to DM (secondary) via `AXFR`/`IXFR`                                                                                             |
| **DM Distribution Channel** (Section 8)    | DM -> Public Authoritative Servers | Out of scope                     | Internal DOI fan-out (e.g., AXFR, rsync, REST, DB copy)                                                                                                                                   |

### Control Channel Operations (Section 6.5)

1. **Zone Template Retrieval (Section 6.5.1):** HNA sends `AXFR` for the Registered Homenet Domain. DM returns a template containing `SOA` (`MNAME` and suggested `REFRESH`, `RETRY`, `EXPIRE`, `MINIMUM`), `NS` RRsets for the DOI's Public Authoritative Servers, and in-domain `A`/`AAAA` glue. HNA MUST validate these records, MUST NOT exceed the SOA timer upper bounds, and MUST NOT list itself in visible `NS` records unless hardened for public load.
2. **DNSSEC Chain of Trust (Section 6.5.2, OPTIONAL):** HNA sends a `DNS UPDATE` (RFC 3007 / RFC 2136) with `ZNAME` = parent zone, `ZTYPE = SOA`, empty Prerequisite and Additional sections, and the `DS` RRset in the Update section. `NOERROR` commits the DM to advertise `DS` to the parent zone; `REFUSED` indicates inability to publish `DS`. Subsequent key rollovers SHOULD use `CDS`/`CDNSKEY` (RFC 7344).
3. **Synchronization Channel IP (Section 6.5.3, OPTIONAL):** Defaults to the HNA's Control Channel source IP. HNA MAY specify a distinct (RECOMMENDED randomly chosen) IP via `DNS UPDATE` carrying `NS` in Update and `A`/`AAAA` in Additional.
4. **Delegation Deletion (Section 6.5.4):** HNA sends `DNS UPDATE Delete` (`ZNAME` = Registered Homenet Domain, `NS` RRset with `TTL = 0`, `CLASS = ANY`, `RDLENGTH = 0`, empty `RDATA`). Upon `NOERROR`, the DM MUST stop serving the zone.

## 3. Reverse Zone, DNSSEC, and Renumbering

- **Public Homenet Reverse Zone (Section 10):** Typically hosted by the upstream ISP alongside DHCPv6-PD (`IA_PD`, RFC 8415) and provisioned via RFC 9527. HNA SHOULD originate reverse Synchronization Channel updates from an IP address within the delegated prefix.
- **DNSSEC Signing (Section 11):** HNA MUST sign both forward and reverse Public Homenet Zones and never exports private DNSSEC signing keys to the DM.
- **Renumbering (Section 12):** On reboot or prefix change, HNA MUST immediately update the DM via the Control Channel and send `DNS NOTIFY`. For make-before-break renumbering with RRset TTL `T`, seamless reachability holds when `Time_OLD_UNREACHABLE - Time_NEW > 2 * T`. In break-before-make (flash renumbering, RFC 8978), unreachable periods can last up to `2 * T`.

## 4. HNA Configuration Model (Appendix B)

RFC 9526 defines a CDDL/JSON configuration object for manual or OAuth-assisted HNA onboarding:

```cddl
hna-configuration = {
  "registered_domain" : tstr,
  "dm" : tstr,
  ? "dm_transport" : "DoT",
  ? "dm_port" : uint,
  ? "dm_acl" : hna-acl / [ +hna-acl ],
  ? "hna_auth_method" : hna-auth-method,
  ? "hna_certificate" : tstr
}
hna-acl = tstr
hna-auth-method /= "certificate"
```

## 5. Security, Privacy, and IANA Considerations

- **WAN Filtering (Section 9):** The HNA's WAN-facing hidden primary MUST filter inbound requests to accept only `SOA` and `AXFR`/`IXFR` from authorized DM certificates and/or ACLs.
- **Privacy (Section 13):** Use `NSEC3` (RFC 5155 / RFC 9276) and block unauthorized `AXFR` to hinder zone walking; keep internal resolution on local Homenet Authoritative Servers to avoid leaking internal queries and survive WAN outages.
- **Entropy & Volatility (Sections 14.3-14.4):** Human-readable names carry less entropy than IPv6 addresses and are less volatile than temporary addresses (RFC 8981); `PTR` queries MAY return `NXDOMAIN` to protect privacy.
- **Key Protection (Section 14.5):** Store private keys in a TPM/SE where available and back up the Control Channel authentication key offline.
- **IANA:** No IANA actions.
