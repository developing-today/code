# Research Supplement: RFC 9432 -- DNS Catalog Zones (E538-E540)

- **Batch**: `21513-b406` (`code-producer-seat`)
- **Track**: Track E (`E538-E540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `8e9c9fcb75d1720e78df70117cc0a27db7df041d`
- **Primary Source**:
  - IETF RFC 9432 (Proposed Standard, July 2023, P. van Dijk, L. Peltan, O. Sury, W. Toorop, C. R. Monshouwer, P. Thomassen, A. Sargsyan): https://www.rfc-editor.org/info/rfc9432/

## 1. Specification Summary

**RFC 9432** (_DNS Catalog Zones_, Standards Track, July 2023) standardizes a DNS-native mechanism for automatically provisioning and synchronizing the **list of served zones** (and per-zone configuration properties) from a primary authoritative name server to secondary name servers using ordinary DNS zone transfer mechanisms (AXFR/IXFR and NOTIFY), rather than out-of-band configuration management scripts.

## 2. Catalog Zone Structure and Schema Mechanics

1. **Schema Version Record (`version.$CATZ`)**: A catalog zone identifies its schema version via a `TXT` resource record at `version.<catalog-zone>` (carrying an integer version string so consumers reject unsupported schemas).
2. **Member Zone Entries (`<unique-id>.zones.$CATZ PTR <member-zone>`)**: Each managed member zone is represented by a `PTR` record beneath the `zones.<catalog-zone>` owner name, keyed by a unique label (`<unique-id>`). Adding a `PTR` entry instructs secondaries to provision the member zone; removing it instructs secondaries to deprovision the zone.
3. **Scoped Per-Member Properties (e.g., `group.<unique-id>.zones.$CATZ`)**: Additional `TXT` or typed property records placed under a member's `<unique-id>.zones.$CATZ` subtree attach extensible metadata (such as `group` tags selecting secondary configuration templates) without requiring vendor-specific out-of-band APIs.
4. **Reuse of Existing DNS Transfer Security**: Because a catalog zone is itself a standard DNS zone, operators can secure provisioning updates with existing TSIG / XFR-over-TLS channels and incremental IXFR deltas.

## 3. Relevance to `developing-today/code`

- **Declarative Replicated Control-Plane Lists**: RFC 9432's pattern -- encoding a dynamic set of managed resources as a versioned, incrementally synced data document over the same transport used for payload replication -- mirrors local-first workspace/collection catalog manifests that replicate membership and per-item properties alongside data.
