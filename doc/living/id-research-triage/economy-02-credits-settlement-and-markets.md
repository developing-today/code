# Research-Inventory Triage — Economy Part 2: Currencies, Control Plane, TigerBeetle, & Markets/Escrow

- **Snapshot commit**: `1fa949378b2941fc14ec377e250676f6400b8784`
- **Generated (UTC)**: `2026-12-09T23:31:13Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 18 un-issued `economy` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0044`, `IDEA-0045`, `IDEA-0387`, `IDEA-0389`, `IDEA-0390`, `IDEA-0391`, `IDEA-0392`, `IDEA-0393`, `IDEA-0394`, `IDEA-0396`, `IDEA-0397`, `IDEA-0399`, `IDEA-0402`, `IDEA-0403`, `IDEA-0404`, `IDEA-0406`, `IDEA-0408`, `IDEA-0411`).
- **Dedupe evidence**: Checked live open GitHub issues (`#2251`, `#2030`, `#2062`, `#2032`, `#2033`, `#2292`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (18 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                            |
| ----------- | ---- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0044` | 2    | **Clustered -> Packet E2-A** | Currencies v1: signed graph definition selecting exactly one binding (graph-native offline fold vs ledger-anchored).               |
| `IDEA-0045` | 2    | **Clustered -> Packet E2-E** | Market and escrow contract with firm whole-fill offer safety (full want bundle or full escrow recovery).                           |
| `IDEA-0387` | 3    | **Clustered -> Packet E2-E** | Cumulative fee rule for partial fills (monotone difference so 100x1 fills equal 1x100 fill).                                       |
| `IDEA-0389` | 3    | **Clustered -> Packet E2-C** | Currency control plane (registry, account factory, gateway) treating ID graph as canonical and registry as derived index.          |
| `IDEA-0390` | 3    | **Clustered -> Packet E2-C** | Currency gateway abuse controls (`#2032`/`#2033`) and minter-signed issue events.                                                  |
| `IDEA-0391` | 3    | **Clustered -> Packet E2-D** | Currency scaling path (Redis -> multi-Turso sharded by currency -> TigerBeetle) behind one invariant-tested backend port.          |
| `IDEA-0392` | 3    | **Clustered -> Packet E2-A** | Currency-definition type (`#2251`) and issuer-rotation consumer layers (`#2030` counting-view pinning, `#2062` admission barrier). |
| `IDEA-0393` | 3    | **Clustered -> Packet E2-E** | ERTP-style capability asset model separating view, receive, bounded-spend, and issue handles.                                      |
| `IDEA-0394` | 3    | **Clustered -> Packet E2-F** | Escrow-rights offline allowances per replica/issuer/asset/epoch preventing offline balance-invariant breaks.                       |
| `IDEA-0396` | 3    | **Clustered -> Packet E2-A** | Graph token formats (`token.define`/`issue`/`transfer`/`burn`/`offer`/`convert_receipt`) with periodic issuer snapshots.           |
| `IDEA-0397` | 3    | **Clustered -> Packet E2-A** | Graph-native currency event contracts with zero issuance cap explicitly permitted.                                                 |
| `IDEA-0399` | 3    | **Clustered -> Packet E2-B** | Issuer key rotation committed to stable identity plus compromise-recovery protocol.                                                |
| `IDEA-0402` | 3    | **Clustered -> Packet E2-F** | Payment receipt contract with explicit provisional (graph-native) vs queued (anchored) finality states.                            |
| `IDEA-0403` | 3    | **Clustered -> Packet E2-F** | Pending-hold purchases and refundable grants riding pending transfers on anchored currencies.                                      |
| `IDEA-0404` | 3    | **Clustered -> Packet E2-A** | Per-ID token issuance with issuer snapshots and signed authorised conversion rates.                                                |
| `IDEA-0406` | 3    | **Clustered -> Packet E2-D** | Real TigerBeetle ledger binding and dev-cluster acceptance runs (`#2292`, replacing in-memory `StubLedger`).                       |
| `IDEA-0408` | 3    | **Clustered -> Packet E2-B** | Supply-account exception marker in signed currency v1 event bodies for fold accounting.                                            |
| `IDEA-0411` | 3    | **Clustered -> Packet E2-B** | Unique-item (cap-one, scale-zero) collectible lifetime issuance/reissuance rules using supply-account exception.                   |

## 2. Issue-Ready Packets

### Packet E2-A: Currencies v1 graph-native & anchored definitions, token formats, and per-ID conversion rates

- **Proposed title**: `feat(id-economy): implement Currencies v1 definitions (#2251), graph token formats, zero-cap issuance, and per-ID conversion rates`
- **Covers**: `IDEA-0044`, `IDEA-0392`, `IDEA-0396`, `IDEA-0397`, `IDEA-0404`
- **Problem statement**: `pkgs/id` lacks the canonical currency-definition type (`#2251`), signed `token.*` graph formats with periodic issuer snapshots, zero-cap issuance support, and signed authorised conversion rates.
- **Acceptance criteria**:
  1. Define currency definitions selecting graph-native or ledger-anchored bindings plus `token.define`/`issue`/`transfer`/`burn`/`offer`/`convert_receipt`.
  2. Support zero issuance cap, per-ID token issuance with authorised conversion rates, and `#2030`/`#2062` consumer hooks.

### Packet E2-B: Issuer key rotation, supply-account exception marker, and cap-one collectible rules

- **Proposed title**: `feat(id-economy): add issuer key rotation/compromise recovery, supply-account event marker, and cap-one collectible rules`
- **Covers**: `IDEA-0399`, `IDEA-0408`, `IDEA-0411`
- **Problem statement**: Signed currency v1 bodies cannot distinguish supply-account issuances from holder issuances (blocking Q2 fold exceptions and cap-one unique collectibles), and issuer key rotation/compromise recovery needs a signed event protocol.
- **Acceptance criteria**:
  1. Add an explicit supply-account marker to signed currency event bodies and enforce cap-one collectible lifetime rules.
  2. Implement signed issuer key rotation and compromise-recovery verification tests.

### Packet E2-C: Currency control plane, gateway abuse controls (`#2032`/`#2033`), and minter-signed issue events

- **Proposed title**: `feat(id-economy): build currency control plane (registry/factory/gateway), abuse budgets (#2032/#2033), and minter-signed issue events`
- **Covers**: `IDEA-0389`, `IDEA-0390`
- **Problem statement**: The currency gateway PoC omits §4.3 step 6 abuse controls (budgets/rate limits) and minter-signed issue events, and needs a derived control plane over the canonical ID graph.
- **Acceptance criteria**:
  1. Enforce gateway budgets/rate limits (`#2032`/`#2033`) and verify minter-signed issue events.
  2. Rebuild the control-plane registry/account factory deterministically as a derived index from the ID graph.

### Packet E2-D: Unified currency ledger backend port and real TigerBeetle binding (`#2292`)

- **Proposed title**: `feat(id-economy): define invariant-tested currency backend port (Redis/multi-Turso/TigerBeetle) and ship TigerBeetle binding (#2292)`
- **Covers**: `IDEA-0391`, `IDEA-0406`
- **Problem statement**: The grant service is only proven against `StubLedger`; production scaling requires one invariant-tested backend port supporting Redis, currency-sharded multi-Turso, and a real TigerBeetle binding (`#2292`).
- **Acceptance criteria**:
  1. Run the shared backend invariant suite against `StubLedger` and the real TigerBeetle dev-cluster binding (`#2292`).

### Packet E2-E: ERTP capability asset model, firm whole-fill market/escrow, and monotone partial-fill fees

- **Proposed title**: `feat(id-economy): implement ERTP capability asset handles, whole-fill escrow safety, and monotone cumulative partial-fill fees`
- **Covers**: `IDEA-0045`, `IDEA-0387`, `IDEA-0393`
- **Problem statement**: Asset handles must separate view/receive/spend/issue authority (ERTP model), market offers need whole-fill escrow safety, and partial fills need monotone cumulative fee accounting so splitting fills cannot game fees.
- **Acceptance criteria**:
  1. Separate ERTP handles so sharing receipts confers zero debit power.
  2. Verify whole-fill escrow atomicity and monotone cumulative fee equivalence across split vs single fills.

### Packet E2-F: Offline escrow-rights allowances, provisional/queued receipts, and pending-hold refundable grants

- **Proposed title**: `feat(id-economy): add offline replica escrow allowances, provisional/queued payment receipts, and pending-hold refundable grants`
- **Covers**: `IDEA-0394`, `IDEA-0402`, `IDEA-0403`
- **Problem statement**: Offline decrements need bounded transferable replica allowances, payment receipts must expose provisional vs queued finality states, and real-service/refundable grants must ride pending holds on anchored currencies.
- **Acceptance criteria**:
  1. Enforce per-(replica,issuer,asset,epoch) offline allowances and explicit provisional/queued receipt states.
  2. Implement pending-hold void/capture flows for refundable grants on anchored currencies.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0044` | 2 | **Clustered -> Packet E2-A** | Currencies v1: signed graph definition selecting exactly one binding (graph-native offline fold vs ledger-anchored). |
     | `IDEA-0045` | 2 | **Clustered -> Packet E2-E** | Market and escrow contract with firm whole-fill offer safety (full want bundle or full escrow recovery). |
     | `IDEA-0387` | 3 | **Clustered -> Packet E2-E** | Cumulative fee rule for partial fills (monotone difference so 100x1 fills equal 1x100 fill). |
     | `IDEA-0389` | 3 | **Clustered -> Packet E2-C** | Currency control plane (registry, account factory, gateway) treating ID graph as canonical and registry as derived index. |
     | `IDEA-0390` | 3 | **Clustered -> Packet E2-C** | Currency gateway abuse controls (`#2032`/`#2033`) and minter-signed issue events. |
     | `IDEA-0391` | 3 | **Clustered -> Packet E2-D** | Currency scaling path (Redis -> multi-Turso sharded by currency -> TigerBeetle) behind one invariant-tested backend port. |
     | `IDEA-0392` | 3 | **Clustered -> Packet E2-A** | Currency-definition type (`#2251`) and issuer-rotation consumer layers (`#2030` counting-view pinning, `#2062` admission barrier). |
     | `IDEA-0393` | 3 | **Clustered -> Packet E2-E** | ERTP-style capability asset model separating view, receive, bounded-spend, and issue handles. |
     | `IDEA-0394` | 3 | **Clustered -> Packet E2-F** | Escrow-rights offline allowances per replica/issuer/asset/epoch preventing offline balance-invariant breaks. |
     | `IDEA-0396` | 3 | **Clustered -> Packet E2-A** | Graph token formats (`token.define`/`issue`/`transfer`/`burn`/`offer`/`convert_receipt`) with periodic issuer snapshots. |
     | `IDEA-0397` | 3 | **Clustered -> Packet E2-A** | Graph-native currency event contracts with zero issuance cap explicitly permitted. |
     | `IDEA-0399` | 3 | **Clustered -> Packet E2-B** | Issuer key rotation committed to stable identity plus compromise-recovery protocol. |
     | `IDEA-0402` | 3 | **Clustered -> Packet E2-F** | Payment receipt contract with explicit provisional (graph-native) vs queued (anchored) finality states. |
     | `IDEA-0403` | 3 | **Clustered -> Packet E2-F** | Pending-hold purchases and refundable grants riding pending transfers on anchored currencies. |
     | `IDEA-0404` | 3 | **Clustered -> Packet E2-A** | Per-ID token issuance with issuer snapshots and signed authorised conversion rates. |
     | `IDEA-0406` | 3 | **Clustered -> Packet E2-D** | Real TigerBeetle ledger binding and dev-cluster acceptance runs (`#2292`, replacing in-memory `StubLedger`). |
     | `IDEA-0408` | 3 | **Clustered -> Packet E2-B** | Supply-account exception marker in signed currency v1 event bodies for fold accounting. |
     | `IDEA-0411` | 3 | **Clustered -> Packet E2-B** | Unique-item (cap-one, scale-zero) collectible lifetime issuance/reissuance rules using supply-account exception. |
