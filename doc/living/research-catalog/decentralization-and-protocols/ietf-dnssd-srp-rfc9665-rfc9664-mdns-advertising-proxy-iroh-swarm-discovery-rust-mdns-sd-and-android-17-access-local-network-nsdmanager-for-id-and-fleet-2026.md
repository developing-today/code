# IETF DNS-SD Service Registration Protocol (`RFC 9665` / `RFC 9664`), Advertising & Discovery Proxies, `iroh` `MdnsDiscovery` (`swarm-discovery`), Rust `mdns-sd`, and Android 17 `ACCESS_LOCAL_NETWORK` / `NsdManager` for `id` and `fleet`

- **Category**: Decentralization & Protocols (Research Library Lane 2)
- **Date**: 2026-12-29
- **Status**: Living Research Reference
- **Tracking**: `Refs #20785` (High relevance to `id` LAN/P2P sync, `iroh`, `fleet`, `homelab`, and Android 17)
- **Related Catalog Articles**:
  - [Hickory DNS 0.26.0–0.26.4 (DoQ, DoH3, Android DNS & DNSSEC Hardening)](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
  - [IETF Happy Eyeballs v3 & `RFC 9460` `SVCB`/`HTTPS`](./ietf-happy-eyeballs-v3-draft-06-and-rfc-9460-svcb-https-2025-2026-quic-http3-ech-racing-getaddrinfo-limits-and-hickory-dns-for-id-fleet-and-cloudflare-2026.md)
  - [Thread Group `TWEED` 1.0 & Wi-SUN FAN 1.1 IPv6 Mesh](./thread-group-tweed-10-dec-2026-and-wi-sun-fan-11-subghz-ipv6-mesh-wsbrd-ofdm-lfn-vs-zigbee-suzi-meshtastic-and-iroh-for-homelab-and-fleet-2026.md)
  - [Tailscale 1.90–1.104 Peer Relays vs. Headscale & `iroh` Relays](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)
  - [Syncthing v2 (SQLite Backend & 3-Connection BEP)](./syncthing-v2-2025-2026-sqlite-backend-3-connection-bep-and-rolling-hash-removal-2026.md)
  - [Magic Wormhole, `croc` v11, and `sendme` (`iroh-blobs`) Pairing & Transfer](./magic-wormhole-rs-081-croc-v11-pqpake-and-fsend-cpaceoquake-vs-sendme-0373-iroh-blobs-for-id-pairing-and-transfer-2026.md)

## 1. Executive Summary

Local-first peer-to-peer systems like **`id`** (running over **`iroh`**) depend on zero-configuration LAN discovery so nearby devices sync directly over Wi-Fi or Ethernet without bouncing traffic through cloud relays. Between June 2025 and December 2026, both the **IETF DNS-SD standards stack** and **mobile OS local-network enforcement** shifted dramatically:

1. **IETF Unicast DNS-SD Registration (`RFC 9665` & `RFC 9664`, June 2025)**: Multicast DNS (`RFC 6762`) degrades badly on dense Wi-Fi, VLAN-segmented homelabs, and battery-constrained sleepy devices. In June 2025, the IETF published **Service Registration Protocol (`RFC 9665`)** and **DNS Update Lease (`RFC 9664`)**, replacing chatty multicast announcements with **unicast DNS Updates** protected by **`SIG(0)` (`RFC 2931`) First Come, First Served (FCFS) Naming** ([RFC 9665](https://www.rfc-editor.org/info/rfc9665/); [IETF `dnssd` WG](https://datatracker.ietf.org/group/dnssd/)). Alongside **`draft-ietf-dnssd-advertising-proxy`** (updated November 16, 2026), **`RFC 8766`** (Discovery Proxy), and **`RFC 8765`** (DNS Push Notifications over `_dns-push-tls._tcp`), services can register once over unicast and remain discoverable across subnets and legacy mDNS links.
2. **Windows Retires NetBIOS/LLMNR, Consolidating on mDNS/DNS-SD**: Microsoft announced its ramp-down of NetBIOS name resolution and LLMNR in June 2025 ([mDNS & DNS-SD Overview, Oct 2026](https://safeguard.sh/resources/blog/mdns-and-dns-sd-explained-how-zero-configuration-service-discovery-works-and-how-to-secure-it)), leaving **mDNS / DNS-SD** as the sole cross-OS LAN discovery baseline across Linux, macOS, Windows, iOS, and Android.
3. **Android 17 (API 37) `ACCESS_LOCAL_NETWORK` Breaks Raw Rust mDNS Sockets**: Official Android `NsdManager` documentation (updated **December 17, 2026**) establishes that apps targeting **API 37 (Android 17+)** now require **`Manifest.permission.ACCESS_LOCAL_NETWORK`** to communicate with local devices—directly impacting raw UDP multicast crates like `iroh::discovery::mdns::MdnsDiscovery` (`swarm-discovery`, `_irohv1._udp.local`) and pure-Rust `mdns-sd` (`0.21.3`) ([Android `NsdManager` Docs](https://developer.android.com/reference/android/net/nsd/NsdManager); [Microsoft Learn API 37 `NsdManager`](https://learn.microsoft.com/en-us/dotnet/api/android.net.nsd.nsdmanager?view=net-android-37.0)). Critically, `NsdManager` introduces a **system service picker** (`DiscoveryRequest.FLAG_SHOW_PICKER` + `FLAG_USER_APPROVED_ONLY`) that grants reboot-persistent access to user-selected local peers _without_ requesting the broad `ACCESS_LOCAL_NETWORK` permission.

## 2. IETF Standards Architecture: From Multicast mDNS to Unicast SRP & Proxies

| Standard / Draft                                         | Status & Date                                  | Wire Mechanism & Security Model                                                                                                    | Core Problem Solved                                                                                                                                                                                                                     |
| -------------------------------------------------------- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`RFC 6762` / `RFC 6763`** (mDNS + DNS-SD)              | Standards Track (2013)                         | Link-local UDP `5353` multicast (`224.0.0.251` / `ff02::fb`), `local.` domain; unauthenticated                                     | Zero-conf single-subnet discovery (`PTR`/`SRV`/`TXT`/`A`/`AAAA`), but high Wi-Fi airtime overhead and easily spoofed                                                                                                                    |
| **`RFC 9665`** (DNS-SD SRP)                              | Proposed Standard (Jun 2025)                   | Unicast DNS Update (`RFC 2136`) to `default.service.arpa.` (or discovered `r._dns-sd._udp`), **`SIG(0)` (`RFC 2931`) FCFS Naming** | Eliminates multicast floods, supports sleepy battery devices, prevents name hijacking via self-signed public key defense ([RFC 9665](https://www.rfc-editor.org/info/rfc9665/))                                                         |
| **`RFC 9664`** (DNS Update Lease)                        | Proposed Standard (Jun 2025)                   | EDNS(0) `UPDATE-LEASE` option carrying `LEASE` and `KEY-LEASE` timers (min `30s` recommended; default `2h` service / `14d` key)    | Prevents stale ghost records when mobile/laptop peers leave the LAN without deregistering ([RFC 9664](https://rfcinfo.com/fr/rfc-9664/))                                                                                                |
| **`draft-ietf-dnssd-advertising-proxy`**                 | WG I-D (updated Nov 16, 2026; target Mar 2027) | SRP registrar advertises unicast-registered services onto legacy mDNS links                                                        | Bridges SRP-only Thread/IoT/mobile peers to legacy mDNS browsers ([IETF `dnssd` WG](https://datatracker.ietf.org/group/dnssd/))                                                                                                         |
| **`RFC 8766` + `RFC 8765`** (Discovery Proxy + DNS Push) | Standards Track (2020)                         | Unicast DNS queries + TLS persistent subscriptions (`_dns-push-tls._tcp`)                                                          | Live cross-subnet service browsing without leaking multicast across VLANs ([Safeguard DNS-SD Guide](https://safeguard.sh/resources/blog/mdns-and-dns-sd-explained-how-zero-configuration-service-discovery-works-and-how-to-secure-it)) |

### How `RFC 9665` FCFS Naming Works (and Its Security Boundary)

Standard `RFC 2136` DNS Update requires either blind trust or pre-shared TSIG secrets—unworkable for ad-hoc P2P/LAN devices. `RFC 9665` solves this with **First Come, First Served (FCFS) Naming**:

- A requester generates an asymmetric keypair, includes its public key in a `KEY` RR (flags set to all zeroes), and signs the SRP Update with **`SIG(0)` (`RFC 2931`)**.
- The SRP registrar accepts the first claim for an unused service/host name and binds it to that `KEY` for the `KEY-LEASE` window (default **14 days**, while the active service `LEASE` defaults to **2 hours**).
- Subsequent updates or renewals for that name **must** be signed by the same `KEY`; another host on the LAN cannot hijack the service name while the key lease is live.
- **Anti-spoofing transport rule**: On networks vulnerable to off-link spoofing, SRP requires **TCP** (rather than UDP) so foreign off-network attackers cannot spoof source IPs to register bogus LAN services ([RFC 9665](https://www.rfc-editor.org/info/rfc9665/)).
- **Important limit**: FCFS Naming proves _continuity_ (same key as initial claimant), not _identity_. Just like `iroh` EndpointIds, higher-layer cryptographic authentication (QUIC TLS Raw Public Keys / `NodeId` verification) remains mandatory after discovery.

## 3. Rust & `iroh` Local Discovery Landscape (`2025`–`2026`)

- **`iroh::discovery::mdns::MdnsDiscovery` (`swarm-discovery`)**: In `iroh v0.34.0` (March 2025), n0 renamed `LocalSwarmDiscovery` to **`iroh::discovery::mdns::MdnsDiscovery`** to make its underlying mDNS mechanism explicit ([iroh v0.34 Release Blog](https://www.iroh.computer/blog/iroh-0-34-0-raw-public-keys)). Under the hood, `swarm-discovery` publishes plain DNS-SD (`RFC 6763`) records under **`_irohv1._udp.local`** carrying the node's `EndpointId` and local addresses, and downstream projects have even built zero-I/O `RFC 6762` wire-compatible implementations for multi-interface handling ([outl CHANGELOG](https://github.com/outlmd/outl/blob/main/CHANGELOG.md); [pion-packages](https://github.com/AFK-surf/pion-packages)).
- **Pure-Rust `mdns-sd` (`keepsimple1/mdns-sd`, `0.21.3`, Dec 2026)**: Actively maintained Apache-2.0/MIT pure-Rust mDNS-SD daemon/client crate (`CHANGELOG.md` updated December 17, 2026) avoiding C dependencies (`avahi-client` / Bonjour `dns_sd.h`) across Linux, macOS, and Windows ([GitHub `mdns-sd`](https://github.com/keepsimple1/mdns-sd/blob/main/CHANGELOG.md)).
- **Trade-off vs. OS Daemons**: Pure-Rust UDP `5353` crates (`swarm-discovery`, `mdns-sd`) are effortless to ship in Nix/Linux/desktop builds and work in headless containers without Avahi D-Bus sockets. However, on **iOS and Android 17+**, bypassing the OS discovery daemon (`Bonjour` / `NsdManager`) collides head-on with multicast filtering, battery policies, and local-network permission gates.

## 4. Android 14–17 `NsdManager`, `MulticastLock`, and `ACCESS_LOCAL_NETWORK`

Mobile OS restrictions are now the #1 operational failure mode for local-first P2P discovery ([Android `NsdManager` Reference, Dec 17, 2026](https://developer.android.com/reference/android/net/nsd/NsdManager); [Local Network Permission Analysis, Oct 2026](https://lopezruiz.net/2026/10/27-android-local-networks.htm)):

1. **`resolveService()` Deprecated (API 34+)**: Replaced by `registerServiceInfoCallback(DiscoveryRequest, Executor, ServiceInfoCallback)` (available via SDK extensions back to Android 13 / T extensions 7 & 22), which merges discovery + resolution and streams live IP/TXT record updates as Wi-Fi addresses churn.
2. **Wi-Fi `MulticastLock` Divergence**: Starting with Android 13 (T extensions 7), `NsdManager` automatically manages multicast reception for foreground apps. **Raw Rust UDP multicast sockets (`swarm-discovery`, `mdns-sd`) do NOT benefit from this**—Wi-Fi firmware drops incoming multicast frames unless the Kotlin host explicitly acquires (and promptly releases) `WifiManager.MulticastLock`.
3. **Android 17 (API 37) `ACCESS_LOCAL_NETWORK` Permission Gate**:
   - Apps targeting **API 37+** require `Manifest.permission.ACCESS_LOCAL_NETWORK` to open local-network sockets or receive raw local-network traffic (testable ahead of time on Android 16 via `adb shell am compat enable RESTRICT_LOCAL_NETWORK <pkg>`).
   - **Zero-Broad-Permission Escape Hatch (`FLAG_SHOW_PICKER`)**: `NsdManager` supports passing `DiscoveryRequest.FLAG_SHOW_PICKER` to `discoverServices` or `registerServiceInfoCallback`, displaying an OS-managed peer picker. Once the user picks a device, Android grants **reboot-persistent permission** to talk to that specific service (`NsdServiceInfo.getHostAddresses()` on `NsdServiceInfo.getNetwork()`), rediscoverable later via `DiscoveryRequest.FLAG_USER_APPROVED_ONLY` and checkable via `checkPermissionForService(...)`—without ever requesting broad `ACCESS_LOCAL_NETWORK`.

## 5. Concrete Relevance & Actionable Design for `id`, `fleet`, and `homelab`

1. **Android 17 Hybrid Discovery Bridge for `id` (`NsdManager` → `iroh` `StaticProvider`)**:
   - Do **not** rely solely on raw Rust `iroh::discovery::mdns::MdnsDiscovery` on Android 17+. Instead, keep `MdnsDiscovery` for Linux/macOS/Windows/Nix desktop peers, and on Android bridge Kotlin `NsdManager` (`registerServiceInfoCallback` for `_irohv1._udp.`) into `iroh` via a custom `Discovery` / `StaticProvider` feeding resolved `(NodeId, SocketAddr)` pairs across `UniFFI`.
   - Support **`FLAG_SHOW_PICKER`** + **`FLAG_USER_APPROVED_ONLY`** for "Pair Nearby Device" flows in `id` Android so privacy-conscious users never have to grant broad `ACCESS_LOCAL_NETWORK` just to sync with a single trusted laptop or homelab node.
   - Never cache raw LAN IP addresses across reconnects; re-query via `ServiceInfoCallback` and verify the remote peer's `iroh` cryptographic `NodeId` (TLS Raw Public Key) before exchanging any sync frames.
2. **`homelab` & `fleet` Cross-VLAN Discovery via `RFC 9665` SRP + Discovery Proxy**:
   - In multi-VLAN homelabs or `fleet` clusters where mDNS multicast is intentionally blocked between Wi-Fi clients and server subnets (e.g., Threadripper / Talos nodes), deploy an **`RFC 9665` SRP registrar + `RFC 8766` Discovery Proxy** (or `RFC 8765` `_dns-push-tls._tcp`) instead of running insecure mDNS reflectors across VLANs. `SIG(0)` FCFS Naming + `RFC 9664` leases (`2h` service / `14d` key) prevent stale endpoints and spoofed LAN registrations.
3. **Browser / Wasm Reality**:
   - Browsers cannot send mDNS multicast or raw UDP. For `id` Web / Launchpad peers, pair LAN `NsdManager`/`MdnsDiscovery` on native nodes with `iroh` relays, `pkarr` DNS discovery, or QR/PAKE pairing ([Magic Wormhole / `sendme` Reference](./magic-wormhole-rs-081-croc-v11-pqpake-and-fsend-cpaceoquake-vs-sendme-0373-iroh-blobs-for-id-pairing-and-transfer-2026.md)).

## 6. Primary Sources & References

- [IETF `RFC 9665`: Service Registration Protocol for DNS-Based Service Discovery (June 2025)](https://www.rfc-editor.org/info/rfc9665/)
- [IETF `RFC 9664`: An EDNS(0) Option to Negotiate Leases on DNS Updates (June 2025)](https://rfcinfo.com/fr/rfc-9664/)
- [IETF `dnssd` Working Group Charter & `draft-ietf-dnssd-advertising-proxy` (Updated Nov 16, 2026)](https://datatracker.ietf.org/group/dnssd/)
- [Android Developers — `NsdManager` API Reference & Android 17 `ACCESS_LOCAL_NETWORK` (Updated Dec 17, 2026)](https://developer.android.com/reference/android/net/nsd/NsdManager)
- [Microsoft Learn — `NsdManager` API 37 Reference (`FLAG_SHOW_PICKER`, `FLAG_USER_APPROVED_ONLY`)](https://learn.microsoft.com/en-us/dotnet/api/android.net.nsd.nsdmanager?view=net-android-37.0)
- [n0 / `iroh` v0.34.0 Blog — `LocalSwarmDiscovery` → `MdnsDiscovery` (`swarm-discovery`)](https://www.iroh.computer/blog/iroh-0-34-0-raw-public-keys)
- [`keepsimple1/mdns-sd` Rust Crate `CHANGELOG.md` (Updated Dec 17, 2026)](https://github.com/keepsimple1/mdns-sd/blob/main/CHANGELOG.md)
- [Safeguard — mDNS, DNS-SD, Discovery Proxy (`RFC 8766`), DNS Push (`RFC 8765`), and Microsoft LLMNR Ramp-Down (Oct 2026)](https://safeguard.sh/resources/blog/mdns-and-dns-sd-explained-how-zero-configuration-service-discovery-works-and-how-to-secure-it)
- [Local Network Discovery, Direct Links, and `RESTRICT_LOCAL_NETWORK` Testing on Android 16/17 (Oct 2026)](https://lopezruiz.net/2026/10/27-android-local-networks.htm)

## 7. Queued Follow-Up Topics for Lane 2

- **`SCION` (`scionproto/scion`) Path-Aware Internet Architecture (2025–2026)**: Cryptographically authenticated packet-carried forwarding state, geofenced path control, and comparison with `iroh` relays & Tailscale Peer Relays for `fleet`.
- **BLE (`Bluetooth Low Energy`) + Wi-Fi Aware (`NAN`) Offline Peer Bootstrap for `iroh` / `id`**: Bridging out-of-band BLE advertisements into direct Wi-Fi/QUIC sync without an access point.
