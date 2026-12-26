# Research-Inventory Triage — Identity Part 2: Directory, Namespaces, & Petnames

- **Snapshot commit**: `3596b36745afc661cf0b488ede2f73bf0546997c`
- **Generated (UTC)**: `2026-12-09T19:58:24Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 9 un-issued `identity` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0009`, `IDEA-0122`, `IDEA-0123`, `IDEA-0124`, `IDEA-0143`, `IDEA-0144`, `IDEA-0146`, `IDEA-0152`, `IDEA-0561`).
- **Dedupe evidence**: Checked GitHub issues (`id-directory OR keyset OR seitan OR petname`, open `#21508`, `#21481`, `#194`, closed `#16715`, `#18852`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (9 Entries)

| Entry ID    | Tier | Disposition                                                    | Target Packet / Existing Issue / Reason                                                                                                                    |
| ----------- | ---- | -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0009` | 1    | **Clustered -> Packet I2-B**                                   | Namespace resolution contract (authority, namespace identity, handler/schema version, registry generation, offline preservation of unknown handler bytes). |
| `IDEA-0122` | 3    | **Clustered -> Packet I2-A**                                   | Directory replication between servers via signed replication log.                                                                                          |
| `IDEA-0123` | 3    | **Clustered -> Packet I2-A**                                   | Directory session persistence (`SessionOpened`/`SessionClosed` journal lines with fsync and replay).                                                       |
| `IDEA-0124` | 3    | **Clustered -> Packet I2-A**                                   | Directory sync between nodes via signed friend envelopes without a central server.                                                                         |
| `IDEA-0143` | 3    | **Clustered -> Packet I2-C**                                   | Open discovery v4: four curation rules (copy, attribution, locality, identity) with signed curator verdict objects.                                        |
| `IDEA-0144` | 3    | **Clustered -> Packet I2-A**                                   | Per-server identity key pinned on first contact so envelopes authenticate both account and delivering server.                                              |
| `IDEA-0146` | 3    | **Deduped -> open `#21508`**                                   | Petnames with Unicode UTS #39 confusable-skeleton anti-mimicry is already filed in `#21508`.                                                               |
| `IDEA-0152` | 3    | **Flagged: already tracked (`#1793`) / remainder in `#21508`** | Statement explicitly cites `#1793` for tags provenance and uploaded-file origin; petname local-vs-shared scope is covered by `#21508`.                     |
| `IDEA-0561` | 2    | **Deduped -> open `#21508`**                                   | Generalized petnames, multi-upstream namespace resolver chains, and target-flip anti-hijack diffing is verbatim `#21508`.                                  |

## 2. Issue-Ready Packets

### Packet I2-A: Directory replication, journaled session persistence, friend-envelope sync, and server-key TOFU pinning

- **Proposed title**: `impl(id-directory,id-sync): add signed directory replication, journaled SessionOpened/SessionClosed replay, and per-server key pinning`
- **Covers**: `IDEA-0122`, `IDEA-0123`, `IDEA-0124`, `IDEA-0144`
- **Problem statement**: `id-directory` currently lacks cross-server replication, durable session-window persistence across restarts (`SessionOpened`/`SessionClosed` with `fsync` to block replay-window reopening), decentralized friend-envelope directory sync, and per-server TOFU key pinning to authenticate delivering servers alongside account signatures.
- **Dedupe evidence**: Checked open issues for `id-directory`; `#194` covers Seitan V2, `#18852` (closed) covered readable keyset governance, and no open issue covers directory replication/session persistence/server-key pinning.
- **Acceptance sketch**:
  1. Persist `SessionOpened`/`SessionClosed` journal records with `fsync` and verify replay prevents reopening closed session windows.
  2. Implement signed directory replication log + friend-envelope sync and TOFU per-server key pinning with mismatch refusal.

### Packet I2-B: Namespace resolution cache contract and offline unknown-handler byte preservation

- **Proposed title**: `impl(id-core): enforce namespace resolution contract (authority, schema version, registry generation, offline unknown-handler preservation)`
- **Covers**: `IDEA-0009`
- **Problem statement**: Namespace resolution caches need to carry authority, namespace identity, handler/schema version, and registry generation, preserving unknown handlers' original bytes offline and refusing writes when a process lacks the declared handler version.
- **Dedupe evidence**: `#21508` covers petname/upstream resolver chains and confusable anti-hijack diffing, not unknown-handler byte preservation or schema-version write refusal.
- **Acceptance sketch**:
  1. Extend resolution cache records with `{authority, namespace_id, handler_schema_version, registry_generation}`.
  2. Add offline round-trip tests proving unknown handler bytes survive untouched and mismatched-version writes fail closed.

### Packet I2-C: Open discovery v4 signed curation verdicts (copy, attribution, locality, identity)

- **Proposed title**: `design(id): specify open discovery v4 four-rule curation verdicts (copy, attribution, locality, identity)`
- **Covers**: `IDEA-0143`
- **Problem statement**: Decentralized discovery without a central index requires signed curator verdict objects scoped to four explicit rules — copy, attribution, locality, and identity — so clients can compose local trust views.
- **Dedupe evidence**: Checked open issues for `identity OR residency` and `id-directory`; no open issue covers open discovery v4 curation verdicts.
- **Acceptance sketch**:
  1. Define the signed curator verdict object schema covering the four rules.
  2. Add deterministic verdict-composition tests demonstrating zero reliance on a central index.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0009` | 1 | **Clustered -> Packet I2-B** | Namespace resolution contract (authority, namespace identity, handler/schema version, registry generation, offline preservation of unknown handler bytes). |
     | `IDEA-0122` | 3 | **Clustered -> Packet I2-A** | Directory replication between servers via signed replication log. |
     | `IDEA-0123` | 3 | **Clustered -> Packet I2-A** | Directory session persistence (`SessionOpened`/`SessionClosed` journal lines with fsync and replay). |
     | `IDEA-0124` | 3 | **Clustered -> Packet I2-A** | Directory sync between nodes via signed friend envelopes without a central server. |
     | `IDEA-0143` | 3 | **Clustered -> Packet I2-C** | Open discovery v4: four curation rules (copy, attribution, locality, identity) with signed curator verdict objects. |
     | `IDEA-0144` | 3 | **Clustered -> Packet I2-A** | Per-server identity key pinned on first contact so envelopes authenticate both account and delivering server. |
     | `IDEA-0146` | 3 | **Deduped -> open `#21508`** | Petnames with Unicode UTS #39 confusable-skeleton anti-mimicry is already filed in `#21508`. |
     | `IDEA-0152` | 3 | **Flagged: already tracked (`#1793`) / remainder in `#21508`** | Statement explicitly cites `#1793` for tags provenance and uploaded-file origin; petname local-vs-shared scope is covered by `#21508`. |
     | `IDEA-0561` | 2 | **Deduped -> open `#21508`** | Generalized petnames, multi-upstream namespace resolver chains, and target-flip anti-hijack diffing is verbatim `#21508`. |
