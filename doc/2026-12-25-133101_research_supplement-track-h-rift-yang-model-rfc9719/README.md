# RIFT YANG Data Model Supplement (RFC 9719)

- **Batch**: 21513-b680 (Track H: H898-H900)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9719, _YANG Data Model for Routing in Fat Trees (RIFT)_ (April 2025, Proposed Standard, RIFT WG / RTG Area)
- **Authors**: Z. Zhang, Y. Wei, S. Ma, X. Liu, B. Rijsman
- **Source URL**: https://www.rfc-editor.org/info/rfc9719/
- **DOI**: https://doi.org/10.17487/RFC9719

## 1. Module Architecture and NMDA Integration (H898)

RFC 9719 defines the YANG 1.1 (RFC 7950), NMDA-compliant (RFC 8342) module `ietf-rift` (`urn:ietf:params:xml:ns:yang:ietf-rift`, prefix `rift`, revision `2025-04-04`) for configuring and monitoring the RIFT protocol (RFC 9692) in Clos / Fat Tree fabrics.

It augments `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol` (from `ietf-routing`, RFC 8349) with `list rift` keyed by `name` (supporting multiple instances) and defines four optional YANG `feature` gates:

- `nonce-delta-adjust`: Configures valid security nonce delta (`1..5`).
- `label-switching`: Enables downstream-assigned interface labels in LIEs.
- `tie-security`: Enables cryptographic security for TIE exchanges.
- `link-security`: Enables per-interface link security envelopes.

## 2. Five Core Subtrees, Actions, and Notifications (H899)

The `ietf-rift` module organizes protocol management into five operational areas:

| Subtree                    | Purpose and Key Defaults / Types                                                                                                                                                                                                                                                            |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `global`                   | `system-id` (64-bit hex `XXXX.XXXX.XXXX.XXXX`), `level` (`0..24`), `pod`, `overload`, `rx-lie-multicast-addr` (`224.0.0.121` / `ff02::a1f7`), `lie-tx-port` (`914`), `hop-limit` (`1` or `255`, default `1`), `algorithm-type` (`spf` / `all-path`), `hal`, `miscabled-links`               |
| `interfaces`               | `rx-flood-port` (`915`), `holdtime` (`3` s), `link-direction-type` (`south`, `north`, `east-west`), `security-checking` (`no-checking`, `permissive`, `loose`, `strict`), LIE FSM `state` (`one-way`, `two-way`, `three-way`, `multiple-neighbors-wait`), neighbor ZTP offers and BFD state |
| `statistics`               | North/south route counts, `spf-statistics` (`n-spf`, `s-spf`), interface flap/LIE drop counters, per-neighbor TIE/TIDE/TIRE queues and security drop counters                                                                                                                               |
| `database`                 | `ties` keyed by `(tie-direction-type, originator, tie-type, tie-number)` with IEEE 802.1AS timestamps, node capabilities, `same-plane-tofs`, prefix monotonic clocks (RFC 8505 TID), and binary `key-value` entries                                                                         |
| `error-set` (notification) | Emits `tie-level-error` (undefined level in LIEs) and `neighbor-error` (wrong neighbor level on an interface)                                                                                                                                                                               |

YANG actions allow operators to clear a single neighbor (`clear-neighbor`), all neighbors on an interface (`clear-all-neighbors`), or SPF/interface/neighbor statistics (`clear-spf-statistics`, `clear-intf-statistics`, `clear-nbr-statistics`).

## 3. Security and Access Control Requirements (H900)

- **Transport & NACM**: Accessed via NETCONF over SSH (RFC 6241 / RFC 6242) or RESTCONF over HTTPS/TLS 1.3 (RFC 8040 / RFC 8446), restricted using NACM (RFC 8341).
- **Write-Sensitive Nodes**: Unauthorized writes under `/rift` (especially `configured-level`, `system-id`, interface settings, or authentication parameters) can force full neighborship rebuilds or permanent adjacency loss.
- **Read-Sensitive Nodes**: Exposing `/rift/database`, `/rift/global/tie-security`, `/rift/interface`, or `/rift/interface/neighbor` reveals full fabric topology and cryptographic key material (key chains per RFC 8177 or explicit keys), which must be protected from unauthorized reads.
- **RPC/Action Gating**: Restrict all `clear-*` actions so unprivileged callers cannot reset adjacencies or wipe diagnostic counters.
