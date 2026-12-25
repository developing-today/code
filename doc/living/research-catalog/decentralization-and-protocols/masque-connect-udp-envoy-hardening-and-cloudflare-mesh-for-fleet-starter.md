# MASQUE `CONNECT-UDP` Envoy Hardening & Cloudflare Mesh for `Fleet`

- **Slug**: `masque-connect-udp-envoy-hardening-and-cloudflare-mesh-for-fleet-starter`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r2` (promoted deep research; expanded from `r1` starter draft)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking**: `Refs #20785`
- **Parent Research**: [HTTP/3 MASQUE, Cloudflare Privacy Proxy, Cloudflare Mesh & Envoy Hardening (Late 2026 Refresh)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)
- **Related Catalog Items**:
  - [Prior baseline: MASQUE `CONNECT-UDP` (RFC 9298) & `CONNECT-IP` (RFC 9484)](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)
  - [Cloudflare `quiche` (`0.26`–`0.30.2`): Boring 5 PQ, Zero-Copy Datagrams & FFI Hardening](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [Quinn (`quinn 0.11.12` & `quinn-proto 0.11.19`) QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)

## 1. Executive Summary & Deployment Split

For `Fleet` and homelab private networking, **Cloudflare Mesh** (formerly WARP Connector) and a hardened self-hosted **Envoy HTTP/3 `CONNECT-UDP`** (RFC 9298) proxy solve complementary failure domains and should not be conflated:

1. **Use Cloudflare Mesh (`warp-cli` headless Linux replicas with HA CIDR routes)** as the default **bidirectional L3/L4 private-network fabric** linking homelab clusters, cloud VPCs, and enrolled operator devices—especially for long-lived TCP workloads (database replication, RDP, SSH, internal control planes) where **source IP preservation**, Zero Trust Gateway policies, and automatic active-passive CIDR failover matter ([Cloudflare Mesh Docs](https://developers.cloudflare.com/learning-paths/replace-vpn/connect-private-network/cloudflare-mesh/), [Cloudflare Mesh HA](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/)).
2. **Reserve self-hosted hardened Envoy HTTP/3 `CONNECT-UDP`** as a **scoped, zero-vendor-lock-in UDP/QUIC egress relay** for `id` / Iroh nodes operating behind restrictive corporate or cellular firewalls that block arbitrary outbound UDP ports while permitting HTTPS/HTTP/3 on port `443` ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/), [MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)).
3. **Never expose an unhardened `CONNECT-UDP` listener**: without HTTP/3-layer auth, proxy-side DNS resolution with metadata/RFC 1918 denylists, capsule/tunnel rate limits, aggressive idle reapers (`30s` idle / `3600s` max), and SIEM reflection alerts, a MASQUE proxy becomes an open UDP DDoS amplifier, SSRF pivot, and covert channel ([MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)).

## 2. Protocol Mechanics & State Models

### 2.1 RFC 9298 `CONNECT-UDP` Over HTTP/3 & QUIC DATAGRAMs

RFC 9298 defines UDP proxying over HTTP using Extended CONNECT (`:method = CONNECT`, `:protocol = connect-udp`, URI template `/.well-known/masque/udp/{target_host}/{target_port}/`, with percent-encoded IPv6 colons) and HTTP Datagrams / Capsule Protocol (RFC 9297) ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/), [MASQUE Explained](https://http.dev/masque)):

- **HTTP/3 vs. HTTP/2 vs. HTTP/1.1**: RFC 9298 recommends HTTP/3 so UDP payloads ride in unreliable **QUIC DATAGRAM frames** (context ID `0`), avoiding TCP-over-TCP head-of-line blocking and preserving QUIC connection migration across network handoffs. HTTP/2 encapsulates datagrams inside stream capsules (incurring TCP HoL blocking), and HTTP/1.1 uses `Upgrade: connect-udp` (holding tunnel data until `101 Switching Protocols` to avoid request-smuggling holes) ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/), [MASQUE Explained](https://http.dev/masque)).
- **MTU & Fragmentation Invariant (RFC 9298 §6.1)**: Because QUIC DATAGRAM frames cannot be fragmented, a proxy receiving an oversized target UDP payload that exceeds the outer QUIC Path MTU **SHOULD NOT** fall back to a reliable `DATAGRAM` capsule (which breaks end-to-end unreliability and DPLPMTUD); instead, it **SHOULD** drop the payload and return an ICMP Packet Too Big message to the target ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).
- **ECN Handling Invariant (RFC 9298 §6.2)**: Because `CONNECT-UDP` does not encapsulate an inner IP header, the proxy **MUST** ignore ECN bits on UDP packets received from targets and **MUST** set `Not-ECT` on UDP packets sent to targets; outer client-to-proxy QUIC ECN remains independent ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).

### 2.2 Cloudflare Mesh Active-Passive HA State Model

Cloudflare Mesh (docs refreshed Sep–Oct 2026) runs the Cloudflare One Client (`warp-cli`) in headless mode on Linux hosts and relies on MASQUE as its default transport ([Cloudflare Mesh HA](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/), [Cloudflare Mesh Best Practices](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/best-practices/)):

- **Creation-Time HA Lock-In**: High availability is enabled by default in the dashboard wizard or via `cf mesh nodes create --name <node> --ha true`, and **cannot be toggled after node creation** ([Cloudflare Mesh HA](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/)).
- **MASQUE Protocol Requirement**: Mesh HA **requires** the node's device profile to use **MASQUE**; it does **not** work if the device profile is configured to use WireGuard ([Cloudflare Mesh HA](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/)).
- **Replica Topology & Failover**: At least two Linux hosts on the **same subnet** register with the **same single node token** and identical Split Tunnel / static route settings, enabling persistent IP forwarding when advertising CIDR prefixes. Exactly one replica holds `ha_status: active` while peers hold `passive` standby; Cloudflare's network automatically promotes a standby replica on disconnect (including during `apt-get install --only-upgrade cloudflare-mesh` upgrades), or operators can trigger manual promotion via dashboard/CLI (`cf mesh nodes connections list --node-id <NODE_ID>`) ([Cloudflare Mesh HA](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/), [Cloudflare Mesh Best Practices](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/best-practices/)).
- **Critical Homelab Footguns**:
  - **Do not install a Mesh node on a host running a DNS service**; deploy Mesh on a dedicated sibling host on the same subnet and advertise the DNS server's CIDR route ([Cloudflare Mesh Best Practices](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/best-practices/)).
  - **CIDR uniqueness**: Within a single virtual network, a CIDR prefix can be assigned to only one tunnel or Mesh node ([Cloudflare Mesh HA](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/)).
  - **Cloudflare source IP range & Unified Routing**: Traffic initiated by Cloudflare services (Load Balancing health checks, Workers) through Mesh originates from `100.64.0.0/12` by default (configurable to avoid CGNAT collisions), and Mesh + Cloudflare WAN requires **Unified Routing** (not Legacy Routing) ([Cloudflare Mesh Best Practices](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/best-practices/)).

## 3. Five-Control Envoy `CONNECT-UDP` Hardening Blueprint

To run a self-hosted Envoy HTTP/3 `CONNECT-UDP` egress proxy safely for `Fleet` or `id`, codify all five controls from the May 2026 hardening baseline ([MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)):

| Control | Envoy Mechanism / Setting | Concrete Baseline Policy | Threat Mitigated |
| :--- | :--- | :--- | :--- |
| **1. HTTP/3-Layer Auth & Tenant Tagging** | `HttpConnectionManager` (`codec_type: HTTP3`, `upgrade_type: connect-udp`) + JWT/mTLS auth filter with `forward_payload_header: x-tenant` | Require `Authorization: Bearer <tenant-token>` or client mTLS before accepting `:method=CONNECT :protocol=connect-udp`; propagate `x-tenant` downstream | Open UDP relay abuse and blind proxy audit logs |
| **2. Proxy-Side DNS + Egress Denylist** | `connect_matcher` on `/.well-known/masque/udp/` + Lua/ext_authz filter + proxy-side DNS resolution | Resolve `<host>` at the proxy (never trust client-supplied IPs), deny cloud metadata (`169.254.169.254`, `fd00:ec2::254`), RFC 1918, and link-local ranges, and enforce positive FQDN allowlist | SSRF to cloud metadata / homelab LAN and DNS-rebinding allowlist bypass |
| **3. Two-Tier Rate & Concurrency Caps** | `envoy.filters.http.local_ratelimit` (capsules) + `envoy.filters.http.admission_control` (tunnels) | Default per-tenant caps: **50 concurrent tunnels**, **50k datagrams/sec**, **100 Mbit/s** sustained | Volumetric UDP amplification and noisy-neighbor exhaustion |
| **4. Aggressive Idle-Tunnel Reaper** | `common_http_protocol_options`: `idle_timeout: 30s`, `max_stream_duration: 3600s` | Close idle UDP tunnels after `30s` (no natural FIN in UDP); force full re-auth and policy re-evaluation every `3600s` | Zombie state leaks and long-lived covert exfiltration channels |
| **5. Wire-Level SIEM Shape Detection** | JSON `FileAccessLog` (`ts`, `tenant`, `target`, `target_ip`, byte/dgram counters) streamed to SIEM | Alert on: (a) `>10x` 30-day p95 datagram rate, (b) `downstream:upstream` byte ratio `>100` (reflection), (c) target resolving to private IP, (d) `>100/min` unauthenticated `CONNECT-UDP` from one IP | Reflection DDoS, allowlist probing, and token-stuffing |

## 4. Transport Trade-Offs & Mobile Cellular Handoff Analysis

| Dimension | Iroh Direct QUIC (Hole-Punched) | Cloudflare Mesh (`warp-cli` MASQUE HA) | Self-Hosted Envoy `CONNECT-UDP` (HTTP/3) |
| :--- | :--- | :--- | :--- |
| **Traversal Through Strict Firewalls** | Needs UDP hole-punch or Iroh HTTPS/WebSocket relay fallback | High (MASQUE over port `443` to Cloudflare anycast edge) | High (blends with standard HTTP/3 traffic on port `443`) |
| **Added Hop / Latency Floor** | Direct P2P (0 relay hops) | 1+ Cloudflare edge PoP hop | 1 self-hosted Envoy ingress hop |
| **Cellular ↔ Wi-Fi Handoff** | Native QUIC connection migration + Iroh path probing | Handled by Cloudflare One Client MASQUE tunnel | Outer HTTP/3 QUIC connection migrates seamlessly; inner Iroh QUIC sees stable proxy socket until `max_stream_duration` (`3600s`) |
| **Control Plane / Trust Model** | Decentralized peer keys + self-hostable relay | Centralized Cloudflare Zero Trust control plane | 100% self-hosted; operator owns auth, DNS, and logs |
| **Operational Burden** | Low (managed in `id` binary) | Medium (2+ Linux HA replicas, MASQUE profile, subnet CIDR rules) | High (Envoy HTTP/3 config, cert rotation, SIEM rules, PMTU tuning) |

## 5. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Specs & Technical Docs)**: RFC 9298 Extended CONNECT framing, QUIC DATAGRAM MTU/ICMP Packet Too Big rule (§6.1), and ECN `Not-ECT` rule (§6.2) ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)); Cloudflare Mesh HA requirements (creation-time `--ha true`, MASQUE-only device profile, active-passive replicas on the same subnet, DNS-host exclusion, `100.64.0.0/12` source IPs, Unified Routing) ([Cloudflare Mesh HA](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/), [Cloudflare Mesh Best Practices](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/best-practices/)); the 5-control Envoy hardening profile and thresholds (`50` tunnels, `50k` dgram/s, `30s` idle, `3600s` max, `>100` byte-ratio alert) ([MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)).
- **Vendor Claims**: Cloudflare positions Cloudflare Mesh as its recommended VPN replacement for bidirectional L3/L4 and long-lived TCP workloads, and markets Cloudflare Privacy Proxy (Enterprise-only) for single/double-hop MASQUE privacy proxying ([Cloudflare Mesh Docs](https://developers.cloudflare.com/learning-paths/replace-vpn/connect-private-network/cloudflare-mesh/), [Cloudflare Privacy Proxy Docs](https://developers.cloudflare.com/privacy-proxy/)).
- **Speculation / Unverified Lab Measurements**: Exact millisecond failover latency between two homelab NixOS/Linux Cloudflare Mesh replicas during active TCP replication, and empirical p99 tail latency of nested Iroh QUIC-inside-Envoy-`CONNECT-UDP` across cellular carrier NAT handoffs (including PMTU overhead when BoringSSL PQ `ClientHello` splits across Initial packets), remain unmeasured in our own lab and require dedicated homelab test runs.

## 6. Cross-Platform, Wasm & Android Implications

- **Android / Mobile**: Running `CONNECT-UDP` over HTTP/3 lets Android clients survive Wi-Fi ↔ 5G NAT rebinding via QUIC connection migration without tearing down inner UDP sessions, whereas HTTP/2 or HTTP/1.1 `Upgrade` proxies suffer TCP resets on handoff. Watch outer+inner QUIC MTU overhead on mobile networks with `1280`-byte IPv6 MTUs so RFC 9298 §6.1 drops do not blackhole inner handshakes.
- **Browser / Wasm**: Browser pages cannot initiate raw RFC 9298 `CONNECT-UDP` tunnels directly from JavaScript/Wasm (they must use WebTransport or HTTP/3 fetch/WebSocket); MASQUE `CONNECT-UDP` applies to native Rust/Android/desktop clients (`id`, `fleet` agents) and browser-level privacy proxies (Safari iCloud Private Relay, Edge Secure Network).

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`Fleet` (Homelab & Cloud Mesh)**: Deploy two headless Linux `warp-cli` replicas per homelab subnet with `--ha true`, MASQUE device profile, persistent IP forwarding, and dedicated non-DNS hosts so `Fleet` control-plane services and cluster nodes get bidirectional L3/L4 reachability with source IP preservation.
- **`id` (Iroh P2P Fallback)**: Keep direct Iroh QUIC + Iroh relays as the primary transport; if enterprise firewall traversal requires an HTTP/3 port-443 UDP proxy, deploy a tightly allowlisted Envoy `CONNECT-UDP` edge behind the 5-control profile above (restricting allowed targets strictly to known `id`/Iroh relay or peer endpoints rather than open internet egress).
- **`Launchpad` & `Super`**: Exposed web UIs continue to terminate via standard Cloudflare Tunnel / HTTP/3 ingress (not MASQUE), while backend `Super` / `Launchpad` workers can reach private homelab `Fleet` endpoints over Cloudflare Mesh (accounting for the `100.64.0.0/12` Cloudflare source IP range in host firewalls).
- **Roc**: No direct Roc runtime dependency; Roc apps embedded in `Fleet` or `id` benefit transparently from the host's transport layer, and Roc-based config generators can emit validated Envoy `CONNECT-UDP` filter snippets and CIDR allowlists.

## 8. Primary Citations

1. [RFC 9298: Proxying UDP in HTTP (IETF, Aug 2022)](https://www.rfc-editor.org/info/rfc9298/)
2. [High availability for Cloudflare Mesh nodes — Cloudflare One Docs (Sep 16, 2026)](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/features/high-availability/)
3. [Connect with Cloudflare Mesh — Cloudflare Learning Paths (Oct 12, 2026)](https://developers.cloudflare.com/learning-paths/replace-vpn/connect-private-network/cloudflare-mesh/)
4. [Cloudflare Mesh Best Practices — Cloudflare One Docs (Sep 16, 2026)](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-mesh/best-practices/)
5. [Cloudflare Privacy Proxy Documentation (Dec 11, 2026)](https://developers.cloudflare.com/privacy-proxy/)
6. [MASQUE and CONNECT-UDP Proxy Security Hardening (May 8, 2026)](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)
7. [MASQUE Explained — HTTP.DEV (Dec 22, 2026)](https://http.dev/masque)
