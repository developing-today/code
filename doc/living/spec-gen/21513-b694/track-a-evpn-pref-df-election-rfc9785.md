# RFC 9785: Preference-Based EVPN Designated Forwarder (DF) Election

- **Batch / Track**: `21513-b694` / Track A (`A919-A921`)
- **Primary Source**: RFC 9785 -- _Preference-Based EVPN Designated Forwarder (DF) Election_ (J. Rabadan, Ed., S. Sathappan, W. Lin, J. Drake, A. Sajassi; IETF BESS WG; June 2025; Proposed Standard; updates RFC 8584)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9785/
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Protocol Update to RFC 8584

RFC 9785 extends the EVPN Designated Forwarder (DF) election framework in RFC 8584 by defining deterministic, operator-controlled **Preference-Based DF Election** with optional **non-revertive** behavior. It applies to both physical Ethernet Segments (RFC 7432) and Virtual Ethernet Segments (RFC 9784) in Single-Active and All-Active multi-homing modes. The Ethernet Tag value MUST NOT be `0` when running these procedures.

RFC 9785 updates the **DF Election Extended Community** (`Type = 0x06`, `Sub-Type = 0x06`, 8 octets total) by repurposing its trailing 2 reserved octets as a 16-bit unsigned integer **DF Preference** field (`0..65535`):

| Field           | Size                 | Encoding / Normative Rule                                                                                                               |
| --------------- | -------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Type / Sub-Type | 2 octets             | `0x06` / `0x06` (EVPN DF Election Extended Community)                                                                                   |
| DF Alg          | 1 octet (low 5 bits) | `0` = Default Modulo (RFC 7432), `1` = HRW (RFC 8584), `2` = Highest-Preference (RFC 9785), `3` = Lowest-Preference (RFC 9785)          |
| Bitmap          | 2 octets             | Bit `0` (`D`, bit 24 of the extended community) = Don't Preempt (`DP`, default `0`); compatible with Bit `1` (`A`, AC-DF from RFC 8584) |
| DF Preference   | 2 octets             | 16-bit unsigned integer (`0..65535`); default MUST be `32767` when omitted by configuration                                             |

## 2. Election Rules, Unanimity, and Tiebreakers

1. **Algorithm Agreement**: All PEs attached to an ES MUST advertise the same DF Alg (`2` or `3`). If peering PEs disagree (for example, one advertises Alg `2` Highest-Preference and another advertises Alg `3` Lowest-Preference, or an older PE lacks support), all PEs MUST fall back to the default DF Algorithm `0` (RFC 7432 modulo).
2. **Primary Selection**:
   - Under **Alg `2` (Highest-Preference)**, the PE advertising the numerically highest DF Preference wins DF status.
   - Under **Alg `3` (Lowest-Preference)**, the PE advertising the numerically lowest DF Preference wins DF status.
3. **Deterministic Tiebreakers** (when two or more PEs advertise equal DF Preference):
   - First, prefer the PE with `DP = 1` over `DP = 0`.
   - Second, prefer the PE with the numerically lowest Originating Router's IP Address (an IPv4 address is always treated as numerically lower than an IPv6 address).
4. **Per-Range Local Policy Override**: A local policy MAY invert Highest-Preference and Lowest-Preference for a specified Ethernet Tag range to load-balance across two PEs. That policy MUST be configured consistently on every PE attached to the ES to prevent packet drops or duplicate BUM traffic. When more than two PEs are attached to the ES, using vES (RFC 9784) is RECOMMENDED instead of local policy overrides.

## 3. Non-Revertive ("Don't Preempt") Recovery Procedure

When `DP = 1` is configured on a PE, recovering from a node or link failure avoids unnecessary traffic disruption caused by immediate preemption:

1. **Boot / Hold Timer**: Upon recovery, the PE runs a boot/hold timer between the `INIT` and `DF_WAIT` FSM states so it can collect peer ES routes before advertising its operational preference.
2. **Reference-PE Comparison**: The recovering PE identifies the current Highest-PE (for Alg `2`) or Lowest-PE (for Alg `3`) among active peers.
3. **Suppressing Preemption**: If the recovering PE's administrative DF Preference would preempt the current DF, it instead advertises an **operational (in-use) DF Preference** equal to the reference-PE's preference together with `DP = 0`. Because the existing DF advertises `DP = 1` (or wins the tiebreak), no switchover occurs.
4. **Subsequent Takeover**: If the active DF later fails and the recovering PE becomes the new Highest-PE / Lowest-PE, it re-advertises its administrative `(Pref, DP = 1)` so it assumes and holds DF status non-revertively against future peer recoveries.

## 4. IANA Allocations and Conformance Checks

- **IANA Registry Updates**:
  - _DF Alg_ registry: `2` = Highest-Preference, `3` = Lowest-Preference.
  - _DF Election Capabilities_ bitmap: Bit `0` = `D` (Don't Preempt Capability).
  - _EVPN Extended Community Sub-Types_: RFC 9785 added as a reference for Sub-Type `0x06`.
- **Conformance Checks**:
  1. Verify default DF Preference is `32767` and default `DP` bit is `0`.
  2. Verify mixed Alg `2` vs Alg `3` advertisements trigger immediate fallback to Alg `0`.
  3. Verify tiebreak precedence: `Pref` -> `DP=1` -> lowest Originating Router IP (IPv4 < IPv6).
  4. Verify a recovering `DP=1` PE advertises `(ref_pref, DP=0)` rather than preempting an active DF, and restores `(admin_pref, DP=1)` after taking over upon peer failure.

## Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `92cc5a45500a`; Surface 4 `L734–L845` lists 98/98 active cron workflows across 193 `.github/workflows/*.yml` files, including `.github/workflows/id-mark-assets.yml` at `L845`):

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
- [`fleet-docs.yml`](../../../../.github/workflows/fleet-docs.yml) (`name: fleet docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
