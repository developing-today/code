# Research Supplement — Asymmetric & Store-and-Forward Transports (ActivityPub, ATProto, Tor, Veilid)

Standalone dated research record for the ID research-supplement workstream (`Refs #21513`, under the no-compile handoff epic `#20785`; programme `Refs #18437`). Annotates Track E §2 (Asymmetric & Mixed Transport Paths: 19-Carrier Matrix & ID-ENV/1) in [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md).

## Provenance

- **Programme:** ID Research Fan-Out (`Refs #18437`) — supplement pass, 2026-12-11
- **Date (UTC):** `2026-12-11`
- **Record folder:** `doc/2026-12-11T01-45-00Z_research_supplement-asymmetric-transports/`

## Contents

- [`README.md`](README.md) — Deployed production lessons and failure modes behind four key carriers in Track E §2's 19-carrier matrix: ActivityPub (fan-out storms, HTTP Signature key-fetch amplification, JSON-LD/delete drift), ATProto (PDS/Relay/AppView split, DID portability, why Jetstream was needed over raw CAR firehose), Tor Onion Services v3 (6-hop latency and Prop#327 PoW DoS defense), and Veilid (route rotation and 32 KiB message chunking), with consequences for ID and three annotations (E1–E3) on the track record.
