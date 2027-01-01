# RFC 9801: Private Line Emulation over Packet Switched Networks (H922-H924)

- **Primary Source**: [RFC 9801 -- Private Line Emulation over Packet Switched Networks](https://www.rfc-editor.org/info/rfc9801/) (S. Gringeri, J. Whittaker, N. Leymann, C. Schmutzer, Ed., C. Brown; PALS WG; July 2025; Proposed Standard; DOI `https://doi.org/10.17487/RFC9801`)
- **Batch / Track**: `21513-b698` / Track H (`H922-H924`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Architecture and Emulated Client Signals

RFC 9801 extends SAToP-style (RFC 4553) bit-stream Virtual Private Wire Service (VPWS) emulation beyond legacy PDH TDM to high-rate constant-bit-rate optical and Ethernet client signals over MPLS or SRv6 Packet Switched Networks (PSNs). The data plane uses PWE3 Native Service Processing (NSP) plus Interworking Functions (IWF) at each PE.

| Client Family | Supported Signals / Line Codes                                                                             | Notes and Defect Signaling                                                                              |
| ------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Ethernet      | 1000BASE-X (8B/10B), 10G/25GBASE-R (64B/66B), 40G/50G/100GBASE-R (multi-lane), 200G/400GBASE-R (256B/257B) | 528/544 rate compensation (`X = 16` or `32`); EEE fast wake supported for >=25G, deep sleep unsupported |
| SONET / SDH   | Constant-bit-rate frames                                                                                   | Propagates `MS-AIS` / `AIS-L`                                                                           |
| Fibre Channel | 1G/2G/4G/8G/16G/32G/64G/128GFC                                                                             | Preserves NOS ordered sets and `K30.7` / `1Eh`                                                          |
| OTN           | Extended ODUk frame                                                                                        | OTUk row 1 columns 8-14 zeroed; propagates `ODUk-AIS`                                                   |

## 2. Encapsulation Format

Each PLE packet carries four layers inside an MPLS or SRv6 PSN tunnel:

1. **PSN Transport Header**: MPLS label stack or IPv6/SRv6 header.
2. **PLE Control Word (4 bytes, per RFC 4385)**:
   - Bits `0..3`: `0000`
   - `L` (Local Attachment Circuit defect), `R` (Remote defect), `RSV`, `FRG`, `LEN = 0`
   - 16-bit Sequence Number (`Seq`)
3. **Mandatory RTP Header (12 bytes)**:
   - `V = 2`, `P = 0`, `X = 0`, `CC = 0`, `M = 0`
   - Dynamic `PT` per RFC 3551
   - `Seq`: equals Control Word `Seq` for 16-bit sequencing, or holds upper 16 bits for 32-bit extended sequencing
   - `Timestamp` and `SSRC`
4. **Fixed-Size Payload**:
   - Implementations MUST support the default payload size of `1024` bytes.
   - Minimum payload size is `64` bytes.
   - Payload size MUST be symmetric and invariant across both directions of a PLE VPWS.

## 3. Timing, De-Jitter, Defects, and Performance Monitoring

- **Timing Model**: Relative network timing using a common reference clock `I` and differential clock recovery carried in RTP timestamps:
  - `125 MHz` RTP clock for client rates `<= 200 Gbps`
  - `250 MHz` RTP clock for client rates `> 200 Gbps`
- **CE-Bound IWF Buffering**: Mandatory de-jitter buffer (typically configured at a 50% fill playout threshold).
- **Packet Loss Concealment**: Lost or dropped packets are replaced with default `0xAA` filler bytes toward the CE.
- **Defect Detection**:
  - **`PLOS` (Packet Loss of Signal)**: Default threshold `1 ms` of consecutive packet loss.
  - **`DEG` (Degraded Signal)**: Default threshold `15%` packet loss ratio over `7` consecutive 1-second intervals (configurable range `2..10` seconds).
- **Performance Monitoring Counters**: `ES-PLE` (Errored Seconds), `SES-PLE` (Severely Errored Seconds), and `UAS-PLE` (Unavailable Seconds, default `10` consecutive SES entry/exit threshold).

## 4. SRv6 Behaviors and IANA Allocations

RFC 9801 defines new SRv6 headend and endpoint behaviors for Layer 1 bit-stream emulation:

| Registry                            | Value            | Name / Behavior                  |
| ----------------------------------- | ---------------- | -------------------------------- |
| IPv6 Next Header (Protocol Numbers) | `147`            | `BIT-EMU` (Bit-stream Emulation) |
| SRv6 Headend Behaviors              | --               | `H.Encaps.L1`, `H.Encaps.L1.Red` |
| SRv6 Endpoint Behaviors             | `158` (`0x009E`) | `End.DX1`                        |
| SRv6 Endpoint Behaviors             | `159` (`0x009F`) | `End.DX1 with NEXT-CSID`         |
| SRv6 Endpoint Behaviors             | `160` (`0x00A0`) | `End.DX1 with REPLACE-CSID`      |

## 5. Verification Checklist (Producer Static Audit)

- Confirm RTP header is never omitted and `LEN = 0` in the 4-byte PLE Control Word.
- Verify default `1024`-byte payload and `64`-byte minimum floor with symmetric VPWS configuration.
- Confirm RTP timestamp clock selection switches cleanly from `125 MHz` (`<= 200 Gbps`) to `250 MHz` (`> 200 Gbps`).
- Verify `BIT-EMU` (`147`) and `End.DX1` (`158-160`) code points match IANA assignments.

## 6. Related Living Specifications

- [`fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) — Surface 7 Cloudflare Worker cron triggers statically audited at `82fc60566434` (17/17 entries matched; `compiled_by_producer: false`).
- [`patch-series-exchange.md`](../../patch-series-exchange.md) — Flat `r3` producer exchange contract.
