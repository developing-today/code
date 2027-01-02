# RFC 9760: Enterprise Profile for the Precision Time Protocol with Mixed Multicast and Unicast Messages (Track D, D910-D912)

- **Batch:** `21513-b688` (Track D: `D910`, `D911`, `D912`)
- **Primary Source:** RFC 9760, _Enterprise Profile for the Precision Time Protocol with Mixed Multicast and Unicast Messages_ (D. Arnold, H. Gerstung, IETF TICTOC WG, May 2025, Proposed Standard) - https://www.rfc-editor.org/info/rfc9760/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. Profile Identity and Network Transport (D910)

RFC 9760 defines an IEEE 1588-2019 (PTPv2.1) Profile using IEEE 1588g terminology (`timeTransmitter` / `timeReceiver`) for enterprise IPv4 and IPv6 networks.

### 1.1 Profile Identification (Section 15)

| Field                   | Value                |
| :---------------------- | :------------------- |
| PTP Profile             | `Enterprise Profile` |
| Profile number          | `1`                  |
| Version                 | `1.0`                |
| Profile identifier      | `00-00-5E-01-01-00`  |
| Specification authority | IETF (TICTOC WG)     |

### 1.2 Network Technology Rules (Section 5)

- MUST operate exclusively over UDP (RFC 768) over IPv4 (RFC 791, IEEE 1588-2019 Annex C) or IPv6 (RFC 8200, IEEE 1588-2019 Annex D).
- A network node MAY run multiple simultaneous PTP instances, but IPv4 and IPv6 instances on the same node MUST operate in different PTP domains.
- Time transfer between IPv4 and IPv6 PTP clocks occurs if and only if a node participates simultaneously in both PTP domains.
- Switches and routers MAY be Transparent Clocks, Boundary Clocks, or PTP-unaware in any combination.
- PTP Ports MUST track received messages by 64-bit `Clock Identity` (not solely IP or Layer 2 addresses), because Transparent Clocks may alter source IP/MAC addresses when retransmitting modified PTP packets.

## 2. Time Transfer, Delay Measurement, and Message Rates (D911)

### 2.1 Mixed Multicast and Unicast End-to-End Exchange (Section 6)

- **Delay mechanism:** End-to-End (E2E) delay measurement MUST be used.
- **Step modes:** TimeTransmitter, Transparent, and Boundary Clocks MAY be one-step or two-step; TimeReceiver Clocks MUST support both.
- **Multicast event/general messages:**
  - `Sync`: MUST be sent as PTP event multicast (UDP port `319`) to the PTP primary IP address (`224.0.1.129` for IPv4; `FF0X:0:0:0:0:0:0:181` for IPv6, `X` in `0x0..0xF`).
  - `Follow_Up` (two-step): MUST be sent as PTP general multicast (UDP port `320`).
  - `Announce`: MUST be sent as PTP general multicast (UDP port `320`) to the PTP primary IP address.
- **Delay Request / Response symmetry:**
  - `Delay_Req` MAY be sent as multicast or unicast PTP event messages (UDP port `319`).
  - TimeTransmitters MUST respond to multicast `Delay_Req` with multicast `Delay_Resp` (UDP port `320`), and to unicast `Delay_Req` with unicast `Delay_Resp` (UDP port `320`).
- **Multi-domain redundancy:** Clocks SHOULD support multiple simultaneous PTP domains (ideally over distinct network paths) so leaf devices can evaluate redundant timeTransmitters as an ensemble to mitigate faulty clocks, path asymmetry, and on-path delay/manipulation attacks.

### 2.2 Message Rates and Timeouts (Section 7)

| Message / Parameter                       | Default                       | Allowed Range / Rule                                                                                      |
| :---------------------------------------- | :---------------------------- | :-------------------------------------------------------------------------------------------------------- |
| `Sync` rate                               | `1 msg/sec`                   | `1 msg / 128 sec` to `128 msg/sec`                                                                        |
| `Delay_Req` rate                          | `1 msg/sec`                   | `1 msg / 128 sec` to `128 msg/sec`                                                                        |
| `Announce` rate                           | `1 msg/sec`                   | MUST NOT be changed from default (`1 msg/sec`)                                                            |
| `Announce Receipt Timeout Interval`       | `3` or `4` Announce Intervals | MUST be `3` for Preferred timeTransmitters and `4` for all other timeTransmitters                         |
| Unicast `Delay_Resp` `logMessageInterval` | Preferred period              | MAY carry the timeTransmitter port's preferred period rather than `0x7F` (negotiated rates are forbidden) |

## 3. Clock Requirements, Forbidden Options, and Interoperability (D912)

### 3.1 Role-Specific Normative Requirements (Sections 8-12)

1. **TimeTransmitter Clocks (Section 8):**
   - MUST obey standard Best TimeTransmitter Clock Algorithm (BTCA, IEEE 1588-2019 Subclause 9.3).
   - MUST NOT enter `timeTransmitter` state without a current UTC leap seconds value.
   - MUST ignore any received unicast negotiation signaling message.
   - When Transparent Clocks replace `Delay_Req` source IPs, timeTransmitters need configured `(Clock Identity -> IP address)` tables to return unicast `Delay_Resp`.
2. **TimeReceiver Clocks (Section 9):**
   - MUST operate properly in the presence of a rogue timeTransmitter and MUST NOT synchronize to any timeTransmitter outside an active Acceptable TimeTransmitter Table.
   - MUST send `Delay_Req` to the IP address learned from multicast `Announce` messages and correlate `Sync`/`Follow_Up` by `Clock Identity`.
3. **Transparent Clocks (Section 10):**
   - MUST NOT change the transmission mode of an Enterprise Profile message (e.g., MUST NOT convert unicast to multicast).
   - Syntonized Transparent Clocks maintain per-domain clock rate offsets.
4. **Boundary Clocks (Section 11):**
   - SHOULD support multiple simultaneous PTP domains with separate software clocks per domain.
   - MUST NOT combine timing information across different PTP domains.
5. **Management and Signaling (Sections 12 & 17):**
   - Management messages targeting a specific clock (`targetPortIdentity.clockIdentity` not all-1s) and targeted signaling messages MUST be sent as unicast.
   - PTP management messages SHOULD NOT be used due to lack of built-in security; prefer secure management such as NETCONF (RFC 6241).

### 3.2 Forbidden PTP Options (Section 13)

Enterprise Profile clocks MUST NOT use:

1. Peer-to-Peer (P2P) delay measurement
2. Grandmaster Clusters
3. Alternate timeTransmitter option
4. Alternate Timescales
5. Unicast discovery
6. Unicast message negotiation
7. Any optional feature requiring Transparent Clocks to alter `Announce` messages

### 3.3 Interoperability and Verification Assertions (Section 14)

- Interoperates with IEEE 1588-2019 Annex I.3 Default Profile (E2E) only when operating over UDP/IPv4 or UDP/IPv6 with unicast targeted management messages.
- Does NOT interoperate with IEEE 1588-2019 Annex I.4 Default Profile (P2P).
- Conformance checks MUST verify: `00-00-5E-01-01-00` profile ID, E2E-only operation, UTC leap-second gating before `timeTransmitter` transition, unicast negotiation signaling ignore behavior, multicast/unicast `Delay_Req`/`Delay_Resp` mode preservation, and domain isolation on Boundary Clocks.

## Fleet Schedule Registry Cross-Reference

- Registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (canonical inventory of scheduled jobs and verification commands; audited at `base_sha` `fa7052e9f50c04833019754ad60ee6a9b466543d` during run `20270102-1714z`).
- Seeded slice `#1`: `## Surface 4 — GitHub Actions schedules (98 entries)` (L792-L912, `sha256[:12]=a404d15ad084`) under seed `Gemini|2027-01-02T17:14:38Z`.
- Surface 4 parity check (L792-L912): `106/107` `on.schedule` workflows matched across `202` workflow files (including quoted `"on":` in `branch-cleanup.yml`; `missing=['tofu-cloudflare.yml']`, `extra=['github-backup-archive.yml', 'pm-console-edge-deploy.yml', 'workflow-lint.yml']`).
- Scope note: Strictly additive doc cross-reference linking the RFC 9760 PTP enterprise profile note to the central fleet schedule registry (`Refs #8805`, `Refs #20785`, `Refs #21513`).
