# Track D Research Supplement: Validated Split-Horizon DNS Authority (RFC 9704)

- **Batch**: `21513-b677`
- **Track & Items**: Track D (`D895-D897`)
- **Primary Source**: [RFC 9704: Establishing Local DNS Authority in Validated Split-Horizon Environments](https://www.rfc-editor.org/info/rfc9704/)
- **DOI**: `https://doi.org/10.17487/RFC9704`
- **Metadata**: January 2025, Proposed Standard, ADD Working Group (INT Area), Authors: T. Reddy.K, D. Wing, K. Smith, B. Schwartz
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9704 defines a cryptographic authorization mechanism that enables a domain owner to delegate authoritative split-horizon DNS resolution for specific subdomains to a network-provided encrypted DNS resolver (DoT, DoH, or DoQ) without granting that resolver blanket authority to filter or spoof public DNS answers. Clients discover the encrypted local resolver via DNR (RFC 9463) or DDR (RFC 9462), receive authorization claims via DHCP, Provisioning Domains (PvD), or IKEv2, and validate those claims through a tamperproof external path (a preconfigured encrypted resolver or local DNSSEC validation).

## 2. Scope, Exclusions, and Core Requirements (Sections 3-4)

- **Special-Use Domain Exclusions**: Special-Use Domain Names defined under RFC 6761 -- including `home.arpa.`, `resolver.arpa.`, `ipv4only.arpa.`, and `local.` -- MUST NOT be validated using this mechanism.
- **Five Architectural Requirements**:
  1. **No loss of security**: Validation must not weaken existing encrypted-DNS or DNSSEC protections.
  2. **Least privilege**: Network-provided local resolvers hold no public-zone signing keys or public-zone secrets.
  3. **Local zone confidentiality**: Internal subdomain topologies and private answers remain hidden from public DNS observers.
  4. **Flexibility**: Supports explicit subdomain lists or wildcard delegation (`"*"`) across multiple provisioning transports.
  5. **DNSSEC compatibility**: Aligns with DNSSEC validation requirements (RFC 9364) and supports optional cross-boundary DNSSEC delegation.

## 3. Authorization Claims and Verification Token Construction (Section 5)

A network provisioning an encrypted resolver conveys an authorization claim tuple:

- `ADN`: Authentication Domain Name of the local encrypted resolver.
- `parent`: Public parent zone authorizing split-horizon resolution.
- `subdomains`: List of delegated subdomains or `"*"` for all subdomains.
- `algorithm`: ZONEMD Hash Algorithm codepoint (per RFC 8976).
- `salt`: High-entropy random salt (`<= 255` octets).

The parent zone operator computes the verification digest:

```text
$TOKEN = hash(len($SALT) || $SALT || $X)
```

Here `$X` is the concatenation of canonically sorted pseudo-FQDNs in which the parent zone suffix is replaced by a zero octet. The operator publishes a DNS TXT Verification Record at `<ADN>._splitdns-challenge.<parent>` containing `token=base64url($TOKEN)` (unpadded base64url encoding). Using a high-entropy salt prevents dictionary enumeration of private subdomain names from the public TXT record.

## 4. Provisioning Transports and IANA Registries (Sections 5.2, 6-7, 13)

- **DHCPv4 / DHCPv6**: Carried in the DHCP Authentication option (RFC 3118 / RFC 8415) using Protocol value `4` ("Split-horizon DNS") and Replay Detection Method `0x00`. For DHCPv4 payloads exceeding 255 octets, option splitting follows RFC 3396.
- **Provisioning Domains (PvD, RFC 8801)**: Conveyed in PvD Additional Information JSON under the `splitDnsClaims` key. RFC 9704 establishes the IANA "PvD Split DNS Claims" registry with five mandatory JSON keys: `resolver`, `parent`, `subdomains`, `algorithm`, and `salt`.
- **IKEv2**: Integrates with `ENCDNS_IP*` encrypted DNS configuration attributes (RFC 9464) for VPN split-horizon deployments.

## 5. Validation Lifecycle and DNSSEC Delegation (Sections 6-7, 10-12)

- **Tamperproof Verification Path**: Clients MUST fetch `<ADN>._splitdns-challenge.<parent>` via an already-trusted external encrypted resolver or validate the TXT record locally with DNSSEC.
- **Cross-Boundary DNSSEC Delegation**: The TXT Verification Record may include an optional `ds=<base64url(DS RDATA)>` attribute authorizing a `resolver.arpa.` DNSKEY for local zone validation. If the local resolver does not hold a globally trusted DNSKEY, claimed subdomains MUST remain unsigned in public DNS to avoid DNSSEC validation failures.
- **Operational Hygiene**: Operators MUST regenerate the salt whenever authorization claims change. Clients MUST re-verify claims prior to TXT TTL or RRSIG expiration and fall back to the public resolver if verification fails.

## 6. Engineering Relevance for `developing-today/code`

- **Private Service Discovery & Zero-Trust DNS (`D895`)**: Provides a standards-track pattern for validating internal enterprise or homelab split-horizon resolvers without disabling strict DoH/DoT/DoQ client enforcement.
- **PvD & DHCP Configuration Schema (`D896`)**: The `splitDnsClaims` JSON structure and mandatory key set directly inform configuration parsers and policy validators in client networking layers.
- **DNSSEC Boundary Policy (`D897`)**: Clarifies the `ds=` TXT delegation rule and unsigned-public-subdomain invariant needed to avoid split-horizon SERVFAIL regressions during DNSSEC rollouts.
