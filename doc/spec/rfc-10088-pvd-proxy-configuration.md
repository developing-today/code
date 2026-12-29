# RFC 10088: Communicating Proxy Configurations in Provisioning Domains

- **Document:** RFC 10088 (Proposed Standard, December 2026)
- **Authors:** T. Pauly (Apple), D. Damjanovic (Microsoft), Y. Rosomakho (Zscaler)
- **Working Group / Area:** Internet Area Working Group (INTAREA) / Internet Area (INT)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10088/
- **DOI:** https://doi.org/10.17487/RFC10088
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10088 defines a structured, JSON-based mechanism for communicating proxy configurations and destination routing rules using Provisioning Domain (PvD, RFC 8801) Additional Information (`application/pvd+json`). It replaces legacy script-based Proxy Auto-Configuration (PAC) and WPAD workflows with declarative, TLS-authenticated configuration supporting modern MASQUE and HTTP proxy protocols (`http-connect`, `https-connect`, `connect-udp` RFC 9298, `connect-ip` RFC 9484, `connect-tcp`, and `socks5`).

## 2. Configuration Fetch and DNS Discovery (Section 2)

- **Fetch request:** Clients retrieve proxy configuration via HTTPS GET (`https` scheme, port `443`, `accept: application/pvd+json`) to `https://<proxy-host>/.well-known/pvd` or an explicitly configured HTTPS URI.
- **Validation invariants:**
  - The JSON `identifier` field MUST match the proxy hostname.
  - The TLS server certificate hostname MUST match both the proxy hostname and the PvD `identifier`.
  - When the PvD is not advertised via an IPv6 Router Advertisement (RA), the `prefixes` array MUST be empty.
- **Caching and refresh:** Clients MUST discard cached configurations once `expires` passes or when a new RA Sequence Number is observed. Retries and refreshes MUST use randomized backoff.
- **DNS SVCB/HTTPS discovery hint:** RFC 10088 registers SVCB/HTTPS SvcParamKey **`pvd`** (IANA Number **`11`**). Its presentation and wire value MUST be empty; its presence serves strictly as an advisory hint that the host publishes a PvD configuration.

## 3. The `proxies` PvD Key (Section 3)

The `proxies` key holds a JSON array of proxy configuration dictionaries. Each dictionary supports:

| Key          | Required | Value Format / Rules                                                                                                                                                            |
| ------------ | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `protocol`   | yes      | Registered protocol token from `Proxy Protocol PvD Values`                                                                                                                      |
| `proxy`      | yes      | `host:port` or URI Template depending on `protocol`                                                                                                                             |
| `mandatory`  | no       | Array of optional/proprietary key names the client MUST understand; if any named key is unknown, the client MUST ignore the entire proxy dictionary. MUST NOT list absent keys. |
| `alpn`       | no       | Array of supported ALPN protocol identifiers                                                                                                                                    |
| `identifier` | no       | Non-empty UTF-8 string naming this proxy entry                                                                                                                                  |

### 3.1 Initial `Proxy Protocol PvD Values` Registry

| Protocol Token  | `proxy` Value Syntax | Notes                                    |
| --------------- | -------------------- | ---------------------------------------- |
| `socks5`        | `host:port`          | SOCKS5 proxy                             |
| `http-connect`  | `host:port`          | HTTP CONNECT over cleartext/upgraded hop |
| `https-connect` | `host:port`          | HTTP CONNECT over TLS                    |
| `connect-udp`   | URI Template         | MASQUE UDP proxying (RFC 9298)           |
| `connect-ip`    | URI Template         | MASQUE IP proxying (RFC 9484)            |
| `connect-tcp`   | URI Template         | HTTP CONNECT-TCP URI template            |

### 3.2 Scoped vs. Default Proxies and Proprietary Extensions

- A proxy dictionary **with** an `identifier` MUST NOT be used for arbitrary traffic; it may ONLY be selected when referenced by a matching `proxy-match` rule.
- A proxy dictionary **without** an `identifier` may be used for any traffic permitted by client policy.
- Proprietary extension keys MUST include an underscore (`_`) in `<vendor_namespace>_<key>` format.

## 4. The `proxy-match` PvD Key (Section 4)

The `proxy-match` key holds a priority-ordered JSON array of destination rule dictionaries evaluated top-to-bottom. Each rule dictionary contains:

- **`proxies` (required):** Ordered array of proxy `identifier` strings to try, or an empty array `[]` meaning matching traffic MUST NOT be proxied (direct bypass).
- **`domains` (optional, non-empty array):** Fully qualified domain names or prefix wildcards (`*.example.com`, which matches both subdomains and `example.com` itself). Clients MUST NOT apply local DNS search suffixes during matching.
- **`subnets` (optional, non-empty array):** IPv4 or IPv6 address literals or CIDR prefixes.
- **`ports` (optional, non-empty array):** Individual port numbers or inclusive `low-high` port ranges.

### 4.1 Rule Evaluation Semantics

1. **Logical AND across properties:** Every match property present in a rule (`domains`, `subnets`, `ports`) MUST match the target destination for the rule to apply.
2. **Proxy capability check:** At least one proxy referenced in `proxies` must be supported by the client and compatible with the connection's transport protocol (unless `proxies` is `[]`).
3. **Fail-closed on unknown keys:** If a rule contains any unknown or unparseable key (including an unrecognized proprietary `_` key), the client MUST ignore that entire rule.
4. **Policy narrowing only:** `proxy-match` rules MUST ONLY narrow -- never expand -- the client's local proxy usage policy.

## 5. Network-Advertised PvDs and Security Considerations (Sections 5-6)

- **No silent interception on untrusted networks:** Proxies advertised via network Router Advertisements MUST NOT be used automatically unless the client has been explicitly provisioned or configured to trust that network/proxy.
- **Resource bounds:** Clients MUST enforce local limits on JSON size, array lengths, and rule counts; if a configuration exceeds those limits, the client MUST ignore the entire proxy configuration.
- **Identity binding:** Strict equality between the TLS certificate hostname, the proxy hostname, and the PvD `identifier` prevents cross-domain proxy hijacking.

## 6. IANA Considerations (Section 7)

RFC 10088 performs five IANA actions:

1. Registers `proxies` and `proxy-match` in the `Additional Information PvD Keys` registry.
2. Creates the `Proxy Information PvD Keys` registry (Expert Review).
3. Creates the `Proxy Protocol PvD Values` registry (Expert Review) seeded with `socks5`, `http-connect`, `https-connect`, `connect-udp`, `connect-ip`, and `connect-tcp`.
4. Creates the `Proxy Destination Rule PvD Keys` registry (Expert Review).
5. Registers DNS SVCB/HTTPS SvcParamKey **`11`** (`pvd`, empty value).
