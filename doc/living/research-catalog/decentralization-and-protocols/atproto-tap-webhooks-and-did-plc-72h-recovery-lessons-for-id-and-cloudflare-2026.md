# Starter Synthesis: AT Protocol Tap Webhooks & `did:plc` 72-Hour Recovery Lessons for `id` & Cloudflare

- **Slug**: `atproto-tap-webhooks-and-did-plc-72h-recovery-lessons-for-id-and-cloudflare-2026`
- **Category**: `decentralization-and-protocols`
- **Lane**: Lane 2 — Decentralization & Protocols
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [AT Protocol Sync `v1.1`, Tap & `did:plc` Deep Dive](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
  - [Iroh `1.0` Wire/API Stability & QNT NAT Traversal](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [Willow Protocol & Meadowcap Final Spec (`2026`)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)

## Key Takeaways

- **Tap (`atproto`)** solves the hardest operational pain of federated/P2P sync — verifying MST proofs, unifying historical backfill with live streams, recovering from cursor desyncs, and pushing filtered JSON to **serverless webhooks** (a natural fit for Cloudflare Workers).
- **`did:plc`'s priority-ordered rotation keys + 72-hour override window** offer a pragmatic blueprint for `id` key recovery without forcing single-device key loss to become permanent identity loss.
- **Scope Boundary**: Because `atproto` is public-only by design, `id`'s private local-first data still belongs on Iroh/Willow/E2EE layers rather than public PDS repos.

## Open Gaps

- Design a Cloudflare Workers Durable Object receiver that verifies CAR/MST proofs or consumes a self-hosted Tap webhook for `id` public catalog publishing.
