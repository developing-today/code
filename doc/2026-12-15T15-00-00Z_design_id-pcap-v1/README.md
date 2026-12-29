# ID-PCAP-v1 design — Phase Capture & Offline Replay Verifier (#21453, IDEA-0475)

- **Issue:** developing-today/code#21453 — slice 1 (specification) of an
  `effort/l` issue; implementation slices are listed in the spec, §11.
- **Lane:** Felix 0856-A, 2026-12-15. Claim:
  https://github.com/developing-today/code/issues/21453#issuecomment-7739146665
- **Contents:** [`id-pcap-v1-spec.md`](./id-pcap-v1-spec.md) — the normative
  ID-PCAP-v1 specification: portable `*.idpcap` archive + graph-native
  encodings, BLAKE3 Merkle input/dep/output commitments, chained
  `prev_phase_receipt_cid`, B19/Ed25519 Gatherer Witness vs Compute Verifier
  receipts, pre-capture credential stripping, B18 scoped-replayable
  encryption, and the zero-network offline replay verification algorithm.
- **Sources:** Track G research record §3
  (`doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/`)
  and the 2026-12-11 supplement on pcap redaction / replay attestation
  (`doc/2026-12-11T10-25-00Z_research_supplement-pcap-redaction-replay-attestation/`).
  Open choices in the sketch are resolved in spec §12.
