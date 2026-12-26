# NAT Traversal, STUN/TURN, ICE, and Relay-First Hole Punching

- **Workstream**: `#21513` (Refs `#18437`, `#20785`)
- **Track / Cells**: Track C (`C46`, `C47`, `C48`)
- **Status**: Additive research supplement (touches no frozen `2026-12-02` track records)
- **Producer seat / batch**: `code-producer-seat` / `21513-b38`
- **Date (UTC)**: `2026-12-12T00:02:00Z`

## 1. Purpose and Scope

Direct peer-to-peer sync between user devices almost always traverses stateful firewalls, carrier-grade NAT (CGNAT), or symmetric NAT mappings. This supplement synthesizes the IETF NAT traversal stack (STUN, TURN, ICE) alongside modern relay-first QUIC hole-punching designs (Tailscale DERP, Iroh relays) to clarify connection establishment, path upgrade, and graceful fallback contracts for `pkgs/id`.

## 2. Primary Precedents and Mechanisms

### C46: STUN, TURN, and ICE Candidate Pair Probing

- **STUN (RFC 8489)**: Lets a peer discover its server-reflexive public IP/port mapping and detect whether its NAT uses endpoint-independent or address/port-dependent mapping ([RFC 8489](https://www.rfc-editor.org/rfc/rfc8489)).
- **TURN (RFC 8656)**: Provides a relay allocation when both peers sit behind restrictive/symmetric NATs or UDP-blocking firewalls, trading relay bandwidth for guaranteed reachability ([RFC 8656](https://www.rfc-editor.org/rfc/rfc8656)).
- **ICE (RFC 8445)**: Orchestrates host, server-reflexive, and relayed candidates via prioritized connectivity checks and role tie-breaking (`controlling` vs. `controlled`) to select the highest-priority working path ([RFC 8445](https://www.rfc-editor.org/rfc/rfc8445)).

### C47: Relay-First, Upgrade-Later Connectivity (Tailscale & Iroh)

- **Tailscale NAT Traversal**: Instead of blocking connection startup on a slow ICE gathering phase, Tailscale establishes immediate encrypted connectivity over a lightweight HTTP/TLS relay (DERP) while asynchronously probing direct UDP paths (including birthday-paradox port spraying for hard NATs) and seamlessly migrating traffic once a direct path succeeds ([Tailscale: How NAT Traversal Works](https://tailscale.com/blog/how-nat-traversal-works)).
- **Iroh Magic Socket**: Built on QUIC, `iroh` routes initial packets through home relays keyed by node public key while running continuous direct-path discovery (`disco` pings), upgrading connections to direct UDP without tearing down the QUIC session or leaking plaintext to the relay ([iroh](https://github.com/n0-computer/iroh)).

### C48: Operational Diagnostics and Path-State Visibility

- **Why Silent Fallback Hurts Users**: A connection that silently falls back to a relay appears "working" but suffers higher latency and lower bulk-sync throughput.
- **Actionable Diagnostics**: Expose per-peer path telemetry (`direct-ipv6`, `direct-ipv4`, `relayed`, RTT, NAT mapping type, last upgrade attempt) in CLI status commands so operators can diagnose CGNAT or firewall blocks immediately.

## 3. Comparative Design Matrix

| Mechanism                  | Time to First Byte      | Handles Symmetric NAT | Relay Sees Plaintext     | Session Continuity on Upgrade     |
| :------------------------- | :---------------------- | :-------------------- | :----------------------- | :-------------------------------- |
| Classic STUN-only          | Medium                  | No                    | N/A                      | N/A                               |
| Full ICE + TURN            | Higher (gather + check) | Yes (via TURN)        | No (end-to-end TLS/DTLS) | Requires ICE restart / nomination |
| Tailscale DERP + WireGuard | Immediate (relay-first) | Yes (relay + spray)   | No (Noise/WireGuard)     | Seamless roaming                  |
| Iroh Relay + QUIC          | Immediate (relay-first) | Yes (relay + disco)   | No (QUIC TLS 1.3)        | Seamless QUIC path migration      |

## 4. Concrete Implications for `pkgs/id`

1. **Preserve relay-first startup**: Never block sync startup on STUN/ICE timeouts; start encrypted QUIC traffic immediately via relay and upgrade asynchronously when direct UDP succeeds.
2. **Surface path state in `id` status/diagnostics**: Report whether each peer is direct or relayed along with observed RTT and IPv4/IPv6 reachability.
3. **Keep relays untrusted and stateless**: Rely strictly on end-to-end peer identity authentication (NodeId / TLS 1.3) so self-hosted or community relays cannot inspect or forge synced payloads.

## 5. Primary Sources (Verified HTTP 200)

1. IETF RFC 8445, _Interactive Connectivity Establishment (ICE)_: https://www.rfc-editor.org/rfc/rfc8445
2. IETF RFC 8489, _Session Traversal Utilities for NAT (STUN)_: https://www.rfc-editor.org/rfc/rfc8489
3. IETF RFC 8656, _Traversal Using Relays around NAT (TURN)_: https://www.rfc-editor.org/rfc/rfc8656
4. Tailscale Engineering, _How NAT traversal works_: https://tailscale.com/blog/how-nat-traversal-works
5. n0-computer, _iroh_ (GitHub): https://github.com/n0-computer/iroh
   | Mechanism | Time to First Byte | Handles Symmetric NAT | Relay Sees Plaintext | Session Continuity on Upgrade |
   | :--- | :--- | :--- | :--- | :--- |
   | Classic STUN-only | Medium | No | N/A | N/A |
   | Full ICE + TURN | Higher (gather + check) | Yes (via TURN) | No (end-to-end TLS/DTLS) | Requires ICE restart / nomination |
   | Tailscale DERP + WireGuard | Immediate (relay-first) | Yes (relay + spray) | No (Noise/WireGuard) | Seamless roaming |
   | Iroh Relay + QUIC | Immediate (relay-first) | Yes (relay + disco) | No (QUIC TLS 1.3) | Seamless QUIC path migration |
6. IETF RFC 8445, _Interactive Connectivity Establishment (ICE)_: https://www.rfc-editor.org/rfc/rfc8445
7. IETF RFC 8489, _Session Traversal Utilities for NAT (STUN)_: https://www.rfc-editor.org/rfc/rfc8489
8. IETF RFC 8656, _Traversal Using Relays around NAT (TURN)_: https://www.rfc-editor.org/rfc/rfc8656
9. Tailscale Engineering, _How NAT traversal works_: https://tailscale.com/blog/how-nat-traversal-works
10. n0-computer, _iroh_ (GitHub): https://github.com/n0-computer/iroh
