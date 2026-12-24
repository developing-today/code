# NATS WebSocket Hardening & JetStream ADR Adoption for Fleet (Starter Draft)

- **Slug**: `nats-websocket-hardening-and-jetstream-adr-adoption-for-fleet-starter`
- **Category**: Messaging Security & Edge Operations
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [NATS Server 2.12 EOL, 2.15.3 & Pre-Auth WebSocket Security Hardening (Late 2026 Refresh)](./nats-212-eol-2153-websocket-cves-and-jetstream-hardening-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Harden `fleet` and homelab NATS deployments post-`2.12` EOL:

1. **Version Floor & WebSocket Posture**: Enforce `nats-server >= 2.15.3` (mitigating `CVE-2026-27571`, `CVE-2026-27889`, `CVE-2025-30215`), disable unnecessary pre-auth WebSocket compression, and scope `$JS.` management permissions strictly to operator accounts.
2. **JetStream ADR Simplifications**: Benchmark replacing custom retry/scheduler daemons with `ADR-51` (`Nats-Schedule`) and `ADR-50` atomic batch publishes.
