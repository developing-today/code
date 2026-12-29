# Research Supplement: Noise Protocol, WireGuard Cryptokey Routing, and Mesh Overlays (Track C: C40-C42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C40 Noise Protocol Framework IK/XX handshake patterns and 0-RTT replay caveats, C41 WireGuard cryptokey routing, stateless cookie DoS defense, and silent-drop stealth, C42 user-space mesh overlays such as boringtun/Tailscale vs. kernel-space tunnels for ID peer connectivity)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Peer-to-peer and self-hosted ID deployments need mutually authenticated, encrypted links between nodes without running a centralized X.509 certificate authority. Noise-based protocols and WireGuard-style mesh overlays offer a minimal, high-assurance alternative:

1. How do Noise handshake patterns (`Noise_IK` vs. `Noise_XX`) trade off 1-RTT speed, identity hiding, and pre-shared static key knowledge?
2. How does WireGuard's cryptokey routing, silent-drop behavior, and stateless cookie mechanism protect exposed UDP endpoints from amplification and CPU-exhaustion DoS?
3. When should ID embed a pure-Rust user-space Noise/QUIC transport (`snow` / `boringtun`) vs. relying on OS-level WireGuard/Tailscale mesh overlays?

## 2. Primary Source Findings

### 2.1 Noise Protocol Handshake Patterns (C40)

The Noise Protocol Framework constructs authenticated key-exchange protocols from Diffie-Hellman operations, AEAD ciphers, and hash functions with zero runtime cipher-suite negotiation (see [The Noise Protocol Framework Specification](https://noiseprotocol.org/noise.html) and [snow: Pure-Rust Noise Implementation](https://github.com/mcginty/snow)).

- **`Noise_IK` (used by WireGuard)**: The initiator already knows the responder's static public key and transmits its own static key encrypted under an ephemeral DH secret in the very first message (1-RTT total). Supports 0-RTT payload data, but 0-RTT messages are replayable unless paired with strict monotonic timestamp/nonce replay windows.
- **`Noise_XX` (used by libp2p / mutual discovery)**: Neither peer needs prior knowledge of the other's static public key; both exchange static keys encrypted under ephemeral DH keys in 1.5 RTT, hiding peer identities from passive eavesdroppers.

### 2.2 WireGuard Cryptokey Routing and DoS Defense (C41)

WireGuard binds each peer's Curve25519 public key directly to allowed IP prefixes (cryptokey routing) and operates over UDP with strict anti-DoS properties (see [WireGuard Go Implementation](https://github.com/WireGuard/wireguard-go)):

- **Silent drop**: Packets failing MAC/authentication are silently discarded with zero reply packets, preventing port scanners from even confirming a WireGuard listener exists and eliminating UDP amplification vectors.
- **Stateless cookie reply**: Under handshake flood load, the responder replies with a lightweight stateless cookie derived from a rotating secret and client IP, forcing the initiator to prove return-routability before the responder spends CPU on expensive DH scalar multiplications.

### 2.3 User-Space Overlays vs. Kernel Tunnels (C42)

Kernel-space WireGuard delivers line-rate throughput with minimal context switching, but requires root/admin privileges (`CAP_NET_ADMIN`) to create TUN interfaces and modify routing tables. User-space implementations such as Cloudflare's Rust `boringtun` and Tailscale's `netstack`/DERP architecture run unprivileged inside application processes and fall back seamlessly to encrypted HTTPS/TCP relays when UDP hole-punching fails (see [Cloudflare boringtun (Rust WireGuard)](https://github.com/cloudflare/boringtun) and [How Tailscale Works](https://tailscale.com/blog/how-tailscale-works)).

- **ID architectural fit**: ID nodes should never require `root` or kernel TUN interfaces just to sync with peers; embedding user-space authenticated transports (QUIC/TLS-raw-pubkey or Noise) covers unprivileged peer sync, while cleanly riding on top of an operator's existing WireGuard/Tailscale overlay when private LAN addressing is desired.

## 3. Design Implications for ID

| Transport Need        | Recommended Pattern for ID                                                    | Guardrail                                                                    |
| :-------------------- | :---------------------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| Known-peer 1-RTT sync | `Noise_IK` (or QUIC + pinned Ed25519 peer IDs)                                | Enforce TAI64N timestamp or nonce replay protection on first-flight messages |
| Open peer discovery   | `Noise_XX` for mutual static-key exchange with passive identity hiding        | Pin discovered static keys in local trust/petname store on first contact     |
| Exposed UDP listeners | Silent-drop unauthenticated packets; stateless cookie under load              | Never emit verbose error packets to unauthenticated UDP senders              |
| Privilege model       | Pure user-space networking by default; optional overlay-agnostic bind address | Never require `CAP_NET_ADMIN` or custom kernel modules for normal ID use     |

## 4. Open Questions and Follow-Up Hooks

- Should ID's peer-to-peer transport standardize exclusively on QUIC (via `iroh`/Quinn with Ed25519 ALPN) to inherit congestion control and multiplexing, reserving raw `Noise` (`snow`) only for constrained/custom framing links?
- How should ID detect when it is already running inside a Tailscale/WireGuard overlay so it prefers direct overlay IPs over external STUN/relay hops?

## 5. Primary Sources

1. [The Noise Protocol Framework Specification](https://noiseprotocol.org/noise.html)
2. [snow: Pure-Rust Noise Protocol Implementation](https://github.com/mcginty/snow)
3. [WireGuard Reference Go Implementation](https://github.com/WireGuard/wireguard-go)
4. [Cloudflare boringtun (Rust WireGuard)](https://github.com/cloudflare/boringtun)
5. [Tailscale: How Tailscale Works](https://tailscale.com/blog/how-tailscale-works)
   | Transport Need | Recommended Pattern for ID | Guardrail |
   | :--- | :--- | :--- |
   | Known-peer 1-RTT sync | `Noise_IK` (or QUIC + pinned Ed25519 peer IDs) | Enforce TAI64N timestamp or nonce replay protection on first-flight messages |
   | Open peer discovery | `Noise_XX` for mutual static-key exchange with passive identity hiding | Pin discovered static keys in local trust/petname store on first contact |
   | Exposed UDP listeners | Silent-drop unauthenticated packets; stateless cookie under load | Never emit verbose error packets to unauthenticated UDP senders |
   | Privilege model | Pure user-space networking by default; optional overlay-agnostic bind address | Never require `CAP_NET_ADMIN` or custom kernel modules for normal ID use |
