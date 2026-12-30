# Track C (C931-C933): A YANG Data Model for PCEP (RFC 9826)

- **Batch**: `21513-b703` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9826](https://www.rfc-editor.org/info/rfc9826/) -- _A YANG Data Model for the Path Computation Element Communication Protocol (PCEP)_ (Proposed Standard, September 2025, IETF PCE WG; D. Dhody, Ed., V. Beeram, J. Hardwick, J. Tantsura; DOI `10.17487/RFC9826`)

## 1. Modules, Namespaces, and Feature Gates (C931)

RFC 9826 defines two NMDA-compliant (RFC 8342) YANG 1.1 modules for configuring and monitoring Path Computation Element Communication Protocol (PCEP, RFC 5440) speakers (PCC, PCE, or dual `pcc-and-pce`). Segment Routing over IPv6 (SRv6) is explicitly out of scope and deferred to a separate PCEP-SRv6 module.

| Module            | Revision     | Namespace                                     | Prefix       | Scope                                                                             |
| ----------------- | ------------ | --------------------------------------------- | ------------ | --------------------------------------------------------------------------------- |
| `ietf-pcep`       | `2025-09-12` | `urn:ietf:params:xml:ns:yang:ietf-pcep`       | `pcep`       | Entity, peers, sessions, LSP-DB, path-keys, notifications, `trigger-resync` RPC   |
| `ietf-pcep-stats` | `2025-09-12` | `urn:ietf:params:xml:ns:yang:ietf-pcep-stats` | `pcep-stats` | Peer/session counters, `reset-statistics` action, `reset-pcep-statistics-all` RPC |

### Optional Feature Gates (`ietf-pcep`)

- Base/optimization: `svec`, `gmpls`, `objective-function`, `global-concurrent`, `path-key`, `p2mp`, `inter-layer`, `h-pce`, `flowspec`
- Stateful & SR-MPLS: `stateful` (RFC 8231), `sync-opt` (RFC 8232), `pce-initiated` (RFC 8281), `sr-mpls` (RFC 8664), `association` (RFC 8697)
- Transport security: `tls` (PCEPS, RFC 8253 / RFC 9645 groupings)

## 2. Core Data Hierarchy and Validation Constraints (C932)

1. **Local Entity (`/pcep/entity`)**:
   - Mandatory `role` (`pcc`, `pce`, `pcc-and-pce`; `must '. != "unknown"'`) and `addr` (`min-elements 1`).
   - Enforces timer invariants: `dead-timer > keepalive-timer` (defaults `120s` and `30s`) and, for PCCs under `stateful-parameter`, `redelegation-timeout < state-timeout`.
   - `pce-info` configures path computation scope bits (`L`, `R`, `Rd`, `S`, `Sd`, `Y`), `0..7` scope preferences, neighbor domains, and `path-key` (`discard-timer` default `10 min`, `reuse-time >= 30 min`).
2. **Peer List (`/pcep/entity/peers/peer[addr]`)**:
   - Flat list keyed by remote IP address (`inet:ip-address-no-zone`); persists across ephemeral sessions to preserve aggregate peer statistics.
   - Peer `role` enforces `must '. != "pcc-and-pce"'` (each peer session role is distinct).
   - Supports `delegation-pref` (`0..7`), `domain-info`, and `auth` (`key-chain`, inline `crypto-algorithm` + `keystring`/`hexadecimal-string` protected by `nacm:default-deny-all`, or `auth-tls` via `ietf-tls-server`/`ietf-tls-client`).
3. **Session List (`/pcep/entity/peers/peer/sessions/session[initiator]`)**:
   - Keyed by `initiator` (`local` or `remote`) so up to two transient sessions can coexist during simultaneous open before one is discarded prior to leaving `OpenWait`.
   - Tracks `sess-state` (`tcp-pending`, `open-wait`, `keep-wait`, `session-up`; `idle` has no entry), negotiated timers (MUST be `0` when not in `session-up`), overload timers, `lspdb-sync` (`pending`/`ongoing`/`finished`), and `recv-db-ver`.
4. **Operational LSP-DB and Path-Keys**:
   - `/pcep/entity/lsp-db/lsp` keyed by `[plsp-id pcc-id lsp-id]` (`plsp-id` range `1..1048575`; `0` and `0xFFFFF` reserved; `srp-id` range `1..4294967294`).
   - `/pcep/entity/lsp-db/association-list` keyed by `[type id source global-source extended-id]` supporting `path-protection`, `disjoint`, `policy`, and `virtual-network`.
   - `/pcep/entity/path-keys/path-key[key]` stores Confidential Path Segments (CPS) with ERO hops from `ietf-te-types`.

## 3. Statistics, RPCs, Notifications, and Security (C933)

- **Notifications (6, mapped 1:1 to RFC 7420 PCEP MIB)**: `pcep-session-up`, `pcep-session-down`, `pcep-session-local-overload`, `pcep-session-local-overload-clear`, `pcep-session-peer-overload`, `pcep-session-peer-overload-clear`. Implementations **MUST** rate-limit notifications via `pcep-notification-max-rate` (`0` discards all).
- **RPCs & Actions**:
  - `ietf-pcep:trigger-resync` (`{stateful, sync-opt}`, `nacm:default-deny-all`): triggers PCE state resynchronization for a target `pcc` address (ignored if invoked on a PCC).
  - `ietf-pcep-stats:reset-statistics` action on both peer and session `stats` containers, plus global `reset-pcep-statistics-all` RPC (`{reset-all}`).
- **PCEPS TLS Policy (`Section 7.1`)**: Uses RFC 9645 TLS groupings; TLS 1.3 (RFC 8446) without 0-RTT early data is recommended; TLS 1.2 remains available behind the deprecated `tls12` feature.
- **Sensitive Subtrees & NACM (`Section 9`)**:
  - Writable: `/pcep/entity/` and `/pcep/entity/peers` (session/delegation disruption), plus `auth` key material (`nacm:default-deny-all`).
  - Readable: `/pcep/entity/lsp-db` (full TE path inventory) and `/pcep/entity/path-keys` (Confidential Path Segments).
  - RPCs: `trigger-resync` (forced continuous resync DoS) and `reset-pcep-statistics-all` (telemetry loss).

## 4. Verification Checklist

- [ ] Verify YANG 1.1 constraint checks: entity `role != "unknown"`, peer `role != "pcc-and-pce"`, `dead-timer > keepalive-timer`, `redelegation-timeout < state-timeout`.
- [ ] Verify transient dual-session keying by `initiator` (`local` vs `remote`) and zeroed timers outside `session-up`.
- [ ] Verify `plsp-id` (`1..1048575`) and `srp-id` (`1..4294967294`) bounds in `/pcep/entity/lsp-db/lsp`.
- [ ] Verify `nacm:default-deny-all` on `keystring`, `hexadecimal-string`, and `trigger-resync`, plus notification rate-limiting.
