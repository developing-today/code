# Starter: Marmot MLS and `NIP-59` Gift Wrap Group Encryption Patterns for `id` (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `decentralization-and-protocols` (Lane 2, Batch 048)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [Nostr `NIP-44`/`NIP-59` & Marmot MLS Deep Dive](./nostr-nip44-nip59-and-marmot-mls-2025-2026-mdk-audit-dual-layer-exporter-secret-encryption-and-decentralized-commit-races-2026.md)

## When to Use This Pattern

Apply **Marmot Protocol (MDK / RFC 9420 MLS)** patterns whenever `id` needs E2EE group messaging over untrusted relays (Nostr, NATS, or Iroh relays) with forward secrecy, post-compromise security, and relay-side metadata obfuscation.

## Security & Protocol Checklist

1. **Separate MLS credentials from identity keys**: Generate distinct, rotatable per-group MLS signing keys rather than signing MLS frames with the user's long-term `id` identity key.
2. **Double-encrypt relay frames**: Wrap serialized `MLSMessage` payloads inside an outer `NIP-44`-style envelope keyed by the epoch's 32-byte MLS `exporter_secret`, published under an ephemeral sender key and a rotatable group ID tag.
3. **Keep Welcomes unsigned & gift-wrapped**: Never sign raw Welcome events (`kind: 444` pattern) or attach group tags; seal and gift-wrap them (`NIP-59`) so leaked Welcomes cannot be published or correlated.
4. **Solve Commit ordering explicitly**: Use either a blind per-room Delivery Service sequencer (e.g., Cloudflare Durable Object) or deterministic commit tie-breaking to prevent multi-relay epoch forks.
