# RFC 9800: Compressed SRv6 Segment List Encoding (G922-G924)

- **Primary Source**: [RFC 9800 -- Compressed SRv6 Segment List Encoding](https://www.rfc-editor.org/info/rfc9800/) (W. Cheng, Ed., C. Filsfils, Z. Li, B. Decraene, F. Clad, Ed.; SPRING WG; June 2025; Proposed Standard; updates RFC 8754; DOI `https://doi.org/10.17487/RFC9800`)
- **Batch / Track**: `21513-b698` / Track G (`G922-G924`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and RFC 8754 Update

RFC 9800 reduces SRv6 Segment Routing Header (SRH) overhead by packing multiple Compressed Segment Identifiers (CSIDs) inside 128-bit SRH Segment List entries while preserving full IPv6 data-plane compatibility. It updates RFC 8754 so that an SRH Segment List entry may carry either a standard 128-bit IPv6 address or a packed `REPLACE-CSID` container, while requiring that the IPv6 Destination Address (DA) in transit always remains a valid SRv6 SID per RFC 9602.

## 2. SID Structure and Length Parameters

Every compressed SRv6 SID is partitioned into four bit-length fields:

| Parameter | Definition                         | Constraint                      |
| --------- | ---------------------------------- | ------------------------------- |
| `LBL`     | Locator-Block Length               | `LBL != 0`                      |
| `LNL`     | Locator-Node Length                | Node identifier portion of CSID |
| `FL`      | Function Length                    | Function portion of CSID        |
| `LNFL`    | Compressed SID Length (`LNL + FL`) | `LNFL != 0`                     |
| `AL`      | Argument Length                    | `AL == 128 - LBL - LNFL`        |

A source node encoding a compressed segment list MUST validate `LBL != 0`, `LNFL != 0`, and `AL == 128 - LBL - LNL - FL`. Control-plane protocols MUST signal the SRv6 SID Structure with Argument bits set to `0` across IS-IS (RFC 9352), OSPFv3 (RFC 9513), BGP (RFC 9252 / RFC 9514), and PCEP (RFC 9603).

## 3. Endpoint Flavors

RFC 9800 defines two endpoint flavors applicable to `End`, `End.X`, `End.T`, `End.B6.Encaps`, `End.B6.Encaps.Red`, and `End.BM` (with `REPLACE-CSID` additionally defined for `End.DX6`, `End.DX4`, `End.DX2`, `End.DX2V`, `End.DT6`, `End.DT4`, `End.DT46`, `End.DT2U`, and `End.DT2M`):

### 3.1 NEXT-CSID Flavor

- **Container Layout**: Each 128-bit entry is a valid SRv6 SID containing `Locator-Block` followed by the first CSID and subsequent CSIDs packed in forward order inside the `Argument` field. Up to `K = floor((128 - LBL) / LNFL)` CSIDs fit in a single 128-bit container.
- **Mandatory Support**: Implementations MUST support `LBL = 32` bits and `LNFL = 16` bits.
- **Forwarding Pseudocode**:
  1. If `DA.Argument != 0`: shift `DA.Argument` left into bit positions `[LBL .. (LBL + AL - 1)]`, zero-fill bits `[(LBL + AL) .. 127]`, decrement IPv6 Hop Limit, and do NOT modify `SRH.Segments Left`.
  2. If `DA.Argument == 0`: pop the next 128-bit entry from the SRH Segment List using standard SRv6 processing.

### 3.2 REPLACE-CSID Flavor

- **Container Layout**: The first entry is a full 128-bit SID whose `Argument` carries `DA.Arg.Index` in the least-significant `ceil(log2(128 / LNFL))` bits (initialized to `0`). Subsequent SRH entries are 128-bit packed containers holding up to `K = floor(128 / LNFL)` CSIDs filled from LSB (`position K - 1` down to `0`).
- **Mandatory Support and Recommendations**: Supports 16-bit and 32-bit `LNFL` (implementations MUST support 32-bit `LNFL`); recommended `LBL` values are `48`, `56`, `64`, `72`, and `80` bits.
- **Forwarding Pseudocode**:
  1. If `DA.Arg.Index > 0`: decrement `DA.Arg.Index` by 1.
  2. If `DA.Arg.Index == 0`: decrement `SRH.Segments Left` and reset `DA.Arg.Index = K - 1`.
  3. Extract the CSID at `DA.Arg.Index` from `Segment List[Segments Left]` and overwrite bits `[LBL .. (LBL + LNFL - 1)]` in the IPv6 DA.
  4. For `End.DT2M`, the 16-bit `Arg.FE2` argument is carried alongside the flavor.

## 4. CSID Allocation and Inter-Domain Behaviors

- **Reserved Sentinel**: CSID value `0` is reserved to mark the end of a compressed container.
- **Identifier Partitioning**: The CSID space is split into a Global Identifiers Block (`GIB`) for node-scoped global SIDs and per-node Local Identifiers Blocks (`LIB`) for local adjacency/service SIDs.
- **Inter-Domain Locator-Block Swap**:
  - **`End.LBS`**: Swaps the active Locator-Block to target block `B2/m` across domain boundaries.
  - **`End.XLBS`**: Performs Layer 3 cross-connect combined with Locator-Block Swap (`B2/m`).
  - Both `End.LBS` and `End.XLBS` are defined for `NEXT-CSID` and `REPLACE-CSID`.

## 5. IANA SRv6 Endpoint Behaviors Allocation Summary

| Code Point Range                | Flavor / Scope          | Notable Entries                       |
| ------------------------------- | ----------------------- | ------------------------------------- |
| `43-50`, `52-59`, `85-97`       | `NEXT-CSID` variants    | `96` (`End.LBS`), `97` (`End.XLBS`)   |
| `101-112`, `114-124`, `127-141` | `REPLACE-CSID` variants | `140` (`End.LBS`), `141` (`End.XLBS`) |

## 6. Verification Checklist (Producer Static Audit)

- Confirm `LBL`, `LNFL`, and `AL` invariants match RFC 9800 validation rules before encoding any SRH container.
- Verify `NEXT-CSID` left-shift does not mutate `Segments Left` while `DA.Argument != 0`.
- Verify `REPLACE-CSID` index wraparound (`0 -> K - 1`) decrements `Segments Left` exactly once per container boundary.
- Confirm CSID `0` is rejected from `GIB` and `LIB` allocation pools.

## 7. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Fields contract L54–L65 per `#4988`; Surface 4 GitHub Actions schedules L792–L912 matching 106/107 top-level `on.schedule` workflows across 202 `.github/workflows/*.yml` files at `fa7052e9f50c` (`.github/workflows/tofu-cloudflare.yml` unregistered)).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`).
