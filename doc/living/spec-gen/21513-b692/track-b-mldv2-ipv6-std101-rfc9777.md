# RFC 9777 (STD 101): Multicast Listener Discovery Version 2 (MLDv2) for IPv6

- Batch: `21513-b692` (Track B: `B916-B918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9777 / STD 101](https://www.rfc-editor.org/info/rfc9777/) -- _Multicast Listener Discovery Version 2 (MLDv2) for IPv6_ (B. Haberman, Ed., IETF PIM WG, March 2025, Internet Standard; updates RFC 2710, obsoletes RFC 3810)
- Related IANA Registry Policy: [RFC 9778 / BCP 57](https://www.rfc-editor.org/info/rfc9778/) (_IANA Considerations for Internet Group Management Protocols_, March 2025)

## 1. Scope and IPv6/ICMPv6 Transport Framing

MLDv2 is the IPv6 counterpart to IGMPv3, enabling IPv6 nodes to report multicast listener state (including source filtering for SSM and ASM) to neighboring IPv6 multicast routers. RFC 9777 promotes MLDv2 to Internet Standard (STD 101), incorporates verified RFC 3810 errata (Errata 4773, 5977, and 6725), and delegates `Flags` field allocation policy to RFC 9778 (BCP 57).

| Field / Requirement       | Normative Value                                                                                                                                        |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Transport Header          | ICMPv6 (`Next Header = 58`)                                                                                                                            |
| IPv6 Hop Limit            | `1` (packets with Hop Limit != 1 MUST be silently discarded)                                                                                           |
| Extension Header          | IPv6 Hop-by-Hop Options header containing IPv6 Router Alert Option (RFC 2711, value `0` for MLD)                                                       |
| Source Address (Queries)  | MUST be a valid IPv6 link-local unicast address (`fe80::/64`); routers MUST silently discard non-link-local Queries                                    |
| Source Address (Reports)  | Link-local unicast (`fe80::/64`), or unspecified (`::`) during pre-DAD bootstrap; routers MUST silently discard Reports with any other source address  |
| Excluded Multicast Scopes | MLD messages MUST NOT be sent for the link-scope all-nodes address (`ff02::1`) or any multicast address with scope `< 2` (interface-local or reserved) |

## 2. Message Types and Encoding

### 2.1 Multicast Listener Query (`ICMPv6 Type = 130`)

- **Version Disambiguation by Message Length**:
  - `24` octets: MLDv1 Query.
  - `>= 28` octets: MLDv2 Query.
  - Any other length (e.g., `< 24` or `25..27` octets): MUST be silently ignored.
- **General Query Destination**: `ff02::1` (link-scope all-nodes multicast address), with Multicast Address field `::` and Number of Sources `0`.
- **16-bit Maximum Response Code** (units of milliseconds):
  - If `< 32768`: `Max Resp Delay = Max Resp Code` (linear, 0 ms to 32,767 ms).
  - If `>= 32768`: floating-point encoding `Max Resp Delay = (mant | 0x1000) << (exp + 3)` where bit 15 is `1`, bits 14..12 are `exp`, and bits 11..0 are `mant`.
- **Flags Field**: Includes `S` (Suppress Router-Side Processing) and `QRV` (Querier's Robustness Variable); remaining reserved bits are managed under BCP 57 (RFC 9778).
- **QQIC (Querier's Query Interval Code)**: 8-bit integer/float encoding in seconds (`< 128` linear; `>= 128` float).

### 2.2 Version 2 Multicast Listener Report (`ICMPv6 Type = 143`)

- Sent to IPv6 destination `ff02::16` (IANA-assigned all-MLDv2-capable routers link-local multicast address).
- Carries one or more Multicast Address Records (`IS_IN`, `IS_EX`, `TO_IN`, `TO_EX`, `ALLOW`, `BLOCK`), each with 128-bit IPv6 multicast address and 128-bit IPv6 source addresses.
- Legacy MLDv1 interoperability recognizes `Type = 131` (Version 1 Multicast Listener Report) and `Type = 132` (Version 1 Multicast Listener Done) via per-interface Host Compatibility Mode and per-group Router Compatibility Mode.

## 3. Router State Machine and Querier Election

Multicast routers maintain per-interface, per-multicast-address state in one of two filter modes:

1. **`INCLUDE(A)`**: Router forwards traffic only from sources in set `A`, each tracked by an individual Source Timer. When all Source Timers expire (`A` becomes empty), the record is deleted.
2. **`EXCLUDE(X, Y)`**: Router tracks a **Requested List (`X`)** of sources with running timers (`> 0`) and an **Exclude List (`Y`)** of sources with expired timers (`0`). Traffic from any source NOT in `Y` is forwarded.
   - **Filter Timer Expiry**: When the group Filter Timer reaches `0`, the router transitions the group from `EXCLUDE(X, Y)` to `INCLUDE(X)` (retaining only sources with active timers in `X`, or deleting the group state if `X` is empty).

- **Querier Election**: Among multiple MLDv2 routers on a shared link, the router with the **lowest 64-bit big-endian IPv6 link-local interface identifier** (comparing the full link-local address in network byte order) wins Querier election; non-queriers suppress General Queries until the Other Querier Present Timer expires.

## 4. Default Timers and Protocol Variables

| Variable                                      | Default Value         | Notes                              |
| --------------------------------------------- | --------------------- | ---------------------------------- |
| `Robustness Variable (RV)`                    | `2`                   | MUST NOT be `0`; SHOULD NOT be `1` |
| `Query Interval (QI)`                         | `125` s               | Interval between General Queries   |
| `Query Response Interval (QRI)`               | `10000` ms (`10` s)   | Expressed in milliseconds in MLDv2 |
| `Multicast Address Listening Interval (MALI)` | `(RV * QI) + 2 * QRI` | Updated per errata to `2 * QRI`    |
| `Last Listener Query Interval (LLQI)`         | `1000` ms (`1` s)     | Wait interval per retransmission   |
| `Last Listener Query Count (LLQC)`            | `RV` (`2`)            | Retransmission count               |
| `Last Listener Query Time (LLQT)`             | `LLQI * LLQC`         | Total wait before pruning state    |

## 5. Conformance Checklist and Implementation Invariants

1. Reject any MLD packet whose IPv6 `Hop Limit != 1`, lacks the IPv6 Router Alert Hop-by-Hop option, or uses a non-link-local source address (except `::` on Reports pre-DAD).
2. Never emit MLDv2 reports for `ff02::1` or any address with IPv6 multicast scope `< 2`.
3. Disambiguate Type `130` Queries strictly by payload length (`24` = MLDv1, `>= 28` = MLDv2, all other lengths silently discarded).
4. Implement 16-bit millisecond `Max Resp Code` decoding (`< 32768` linear; `>= 32768` `(mant | 0x1000) << (exp + 3)`).
5. Enforce `EXCLUDE(X, Y) -> INCLUDE(X)` transition on Filter Timer expiry and `MALI = (RV * QI) + 2 * QRI`.

## Fleet Schedule Registry & CI Cross-Reference

Recurring documentation, drift, and verification cadences governing this repository are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `fa7052e9f50c`: `Verification` L66–L355 5/5 cited in-repo paths present and `Surface 4` GitHub Actions schedules `L792–L912` 106/107 top-level `on.schedule` workflows matched across 202 `.github/workflows/*.yml` files; `.github/workflows/tofu-cloudflare.yml` unregistered).

Relevant scheduled workflows:

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`)
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
- [`fleet-docs.yml`](../../../../.github/workflows/fleet-docs.yml) (`name: fleet docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
- [`id-docs.yml`](../../../../.github/workflows/id-docs.yml) (`name: id docs`, `workflow_call`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
