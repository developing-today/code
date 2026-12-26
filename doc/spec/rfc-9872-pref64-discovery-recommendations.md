# RFC 9872: Recommendations for Discovering IPv6 Prefix Used for IPv6 Address Synthesis

- **RFC:** 9872
- **Title:** Recommendations for Discovering IPv6 Prefix Used for IPv6 Address Synthesis
- **Category:** Informational (IETF Stream, IPv6 Operations Working Group / OPS Area)
- **Published:** September 2025
- **Authors:** N. Buraglio, T. Jensen, J. Linkova
- **DOI:** `10.17487/RFC9872`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9872/>
- **Related Standards:** RFC 8781 (PREF64 RA Option), RFC 7050 (DNS64-based PREF64 Discovery), RFC 6052, RFC 6144, RFC 6146, RFC 6147, RFC 6877 (464XLAT), RFC 7915 (SIIT), RFC 8305 (Happy Eyeballs v2), RFC 8880 (`ipv4only.arpa.`), RFC 9463 (DNR), RFC 6105 (RA-Guard)

## 1. Purpose and Scope

Networks deploying IPv4-IPv6 translation (NAT64 per RFC 7915 and RFC 6144) require endpoints to learn the IPv6 synthesis prefix (`Pref64::/n` per RFC 6052). Dynamic PREF64 discovery enables endpoints to:

1. Implement the Customer-side Translator (CLAT) function in 464XLAT (RFC 6877).
2. Synthesize IPv6 literals from IPv4 literals (Section 7.1 of RFC 8305).
3. Perform local DNS64 synthesis (RFC 6147).
4. Support applications relying on IPv4 address referral (Section 3.2.2 of RFC 7225).

RFC 9872 establishes operational and implementation guidance recommending Neighbor Discovery Router Advertisement (RA) delivery of PREF64 (RFC 8781) over the legacy DNS64 heuristic discovery procedure (RFC 7050).

## 2. Core Terminology

- **DNS64:** Mechanism for synthesizing AAAA records from A records (RFC 6147).
- **NAT64:** Generalized IPv4/IPv6 header translator implementing RFC 7915 in stateful (RFC 6146) or stateless (RFC 6877 CLAT) mode within the RFC 6144 framework.
- **PREF64:** `Pref64::/n` IPv6 prefix used for IPv6 address synthesis (RFC 6146, RFC 6052).
- **RA:** Router Advertisement packet in IPv6 Neighbor Discovery (RFC 4861) and SLAAC (RFC 4862).
- **SLAAC:** Stateless Address Autoconfiguration (RFC 4862).

## 3. Normative Recommendations

### 3.1 Endpoint Behavior (Section 3.1)

- Endpoints **SHOULD** attempt to obtain PREF64 information from Router Advertisements per RFC 8781 instead of using RFC 7050.
- In the absence of PREF64 information in RAs, an endpoint **MAY** fall back to the RFC 7050 DNS64 heuristic procedure.
- This preference order aligns with Section 5.1 of RFC 8781.

### 3.2 Operator Deployment and Migration (Section 3.2)

- Network operators deploying NAT64 **SHOULD** advertise PREF64 in Router Advertisements per RFC 8781.
- **Mobile Network Exception (Section 3.2.1):** Although modern mobile operating systems widely support RFC 8781, deployed mobile network equipment frequently lacks support for inserting the PREF64 RA Option. Immediate deployment is therefore not currently applicable to mobile operators; mobile environments are encouraged to enable RFC 8781 as infrastructure upgrades or software updates make it practical.
- **Coexistence and Migration (Section 3.2.2):** Operators may run RFC 8781 and RFC 7050 concurrently while legacy endpoints lacking RFC 8781 support remain on the network. Adding RFC 8781 is safe immediately because compliant endpoints always prefer RA-delivered PREF64 over RFC 7050. Retiring DNS64-based discovery reduces overall DNS64 dependency and avoids DNSSEC/DNS64 incompatibilities (Section 6.2 of RFC 6147).

## 4. Documented Limitations of RFC 7050 (Section 4)

All five classes of RFC 7050 issues below are eliminated by advertising PREF64 via the RFC 8781 RA Option:

1. **Dependency on Network-Provided Recursive Resolvers (Section 4.1):** RFC 7050 requires querying the network-provided DNS64 resolver for `ipv4only.arpa.`. Devices or applications configured with alternative or local recursive resolvers rarely implement RFC 8880 special treatment for `ipv4only.arpa.`, breaking discovery. Split-tunnel VPN clients that steer DNS to enterprise resolvers without DNS64 fail to discover the local network's PREF64. Even when both resolvers happen to use the Well-Known Prefix `64:ff9b::/96` (RFC 6052), network transitions cannot distinguish networks without NAT64 or networks using a Network-Specific Prefix (NSP, RFC 6144).
2. **Network Stack Initialization Delay (Section 4.2):** SLAAC hosts typically acquire full IPv6 configuration from a single RA. RFC 7050 adds at least one post-configuration DNS round-trip before PREF64 is available, delaying CLAT initialization and impairing IPv4-only applications during startup.
3. **Latency in Update Propagation (Section 4.3):** Section 3 of RFC 7050 requires caching synthetic AAAA replies and repeating discovery 10 seconds before TTL expiry. Operators cannot push immediate PREF64 changes or withdrawals (such as outage failover or rogue prefix revocation) without disconnecting clients or pre-lowering TTLs on DNS64 servers they may not control. RFC 8781 allows immediate updates via unsolicited RAs.
4. **Multihoming Implications (Section 4.4):** Section 3 of RFC 7050 instructs nodes to inspect and utilize all returned AAAA prefixes, but provides no reliable mapping between a DNS64 response and a specific ISP uplink, IPv6 source prefix, or default gateway. RA-based discovery binds each PREF64 to the advertising router so hosts can select the matching source address and next hop.
5. **Security Channel Ambiguity (Section 4.5):**
   - *Redundant Defense Surface (Section 4.5.1):* RFC 7050 requires a "secure channel" to the DNS64 server in addition to link-layer RA defenses such as RA-Guard (RFC 6105). Using RFC 8781 consolidates trust onto a single defended control plane.
   - *IPsec VPN Example (Section 4.5.2):* Common OS DNS clients do not use IPsec VPN tunnels to reach local DNS64 servers; modern DNS encryption (RFC 9499) advertised via DNR (RFC 9463) is more appropriate for encrypted DNS transport.
   - *Link-Layer Encryption Example (Section 4.5.3):* Relying solely on link-layer encryption does not protect higher-layer DNS traffic from on-path observers beyond the first hop, contradicting RFC 7050 Section 2.2's definition of a secure channel.

## 5. Security and IANA Considerations

- **Security (Section 5):** Preferring RA-based PREF64 discovery mitigates spoofed and rogue DNS64 response vectors (Section 7 of RFC 7050). Implementations must still apply the RA security considerations in Section 7 of RFC 8781 (including RA-Guard per RFC 6105 where applicable).
- **IANA (Section 6):** RFC 9872 requires no IANA actions.

## 6. Conformance Checklist for Local Implementations

- [ ] Prefer RFC 8781 PREF64 RA Option over RFC 7050 whenever present on an interface.
- [ ] Bind each discovered PREF64 to the originating interface and advertising router for multihomed next-hop and source-address selection.
- [ ] Treat RFC 7050 (`ipv4only.arpa.`) strictly as an optional fallback when no RA PREF64 option is advertised.
- [ ] Apply unsolicited RA updates immediately to refresh or withdraw PREF64 state without waiting for DNS TTL expiration.
