# RFC 9986: Meticulous Keyed ISAAC for Bidirectional Forwarding Detection (BFD) Optimized Authentication

- **Status:** Experimental (IETF Stream; not RFC 5880 compliant)
- **Working Group / Area:** BFD / RTG
- **Published:** June 2026
- **Authors:** A. DeKok (InkBridge), M. Jethanandani (Arrcus), S. Agarwal (Arrcus), A. Mishra (Aalyria), J. Haas (HPE)
- **DOI:** 10.17487/RFC9986
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9986/

## 1. Overview and Scope

RFC 9986 specifies the concrete **Meticulous Keyed ISAAC** Optimized Authentication Modes for BFD (building on RFC 9985). It pairs existing cryptographic BFD authentication (Meticulous Keyed MD5 or SHA-1, RFC 5880 Sections 6.7.3-6.7.4) as the More Computationally Intensive (MCI) mode (`Opt. Mode = 1`) with an ISAAC CSPRNG stream as the Less Computationally Intensive (LCI) mode (`Opt. Mode = 2`) for unchanged `Up` keepalive packets.

Packets authenticated with ISAAC Format carry a 32-bit pseudorandom `Auth Key` rather than a per-packet integrity hash; therefore, ISAAC Format **MUST NOT** be used to signal BFD state changes.

## 2. Assigned BFD Auth Types and Wire Formats (Sections 4 & 14.1)

| Auth Type | Name                                                  | MCI Mode (`Opt. Mode = 1`)                                                                            | LCI Mode (`Opt. Mode = 2`)    |
| --------- | ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | ----------------------------- |
| `7`       | Optimized MD5 Meticulous Keyed ISAAC Authentication   | MD5 Format, `Auth Len = 24` (16-byte digest)                                                          | ISAAC Format, `Auth Len = 16` |
| `8`       | Optimized SHA-1 Meticulous Keyed ISAAC Authentication | SHA-1 Format, `Auth Len = 28` (20-byte hash; note text states 16-byte in 4.3, total section 28 bytes) | ISAAC Format, `Auth Len = 16` |

### 2.1 ISAAC Format (`Opt. Mode = 2`, 16 Bytes)

```
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   Auth Type   |  Auth Len=16  |  Auth Key ID  |  Opt. Mode=2  |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        Sequence Number                        |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                             Seed                              |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                           Auth Key                            |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- `Sequence Number`: Meticulously incremented by `1` on every transmitted packet (unsigned 32-bit circular counter).
- `Seed`: 32-bit CSPRNG value generated once per `Up` transition, unchanged while `Up`.
- `Auth Key`: 32-bit ISAAC output corresponding to `(Secret Key, Seed, Your Discriminator, Sequence Number)`.

## 3. State Variables and Seeding (Sections 5, 8, 10)

### 3.1 Directional State Variables

Each BFD session maintains two independent ISAAC instances (transmit and receive) tracked by:

- Transmit: `bfd.MetKeyIsaacXmitKeyKnown` (bool, init `false`), `bfd.MetKeyIsaacXmitAuthBase` (`uint32`), `bfd.MetKeyIsaacXmitAuthIndex` (`uint8`), `bfd.MetKeyIsaacXmitAuthSeed` (`uint32`), `bfd.MetKeyIsaacXmitAuthData` (opaque CSPRNG state).
- Receive: `bfd.MetKeyIsaacRcvKeyKnown` (bool, init `false`), `bfd.MetKeyIsaacRcvAuthBase` (`uint32`), `bfd.MetKeyIsaacRcvAuthIndex` (`uint8`), `bfd.MetKeyIsaacRcvAuthSeed` (`uint32`), `bfd.MetKeyIsaacRcvAuthData` (opaque CSPRNG state).

### 3.2 Secret Key Constraints (Section 8)

- Length MUST be at least `8` octets, SHOULD NOT exceed `128` octets, and MUST NOT exceed `1015` octets (due to seed buffer size). At least `16` octets is RECOMMENDED (Section 15.1).
- Management interfaces MUST accept ASCII strings and SHOULD accept arbitrary binary keys in hexadecimal form.
- A session MUST NOT change `Auth Key ID` mid-session; key rotation requires administratively disabling and re-establishing the session.

### 3.3 ISAAC Initialization Structure and Test Vector (Section 10)

All internal ISAAC state is zeroed, then the initialization buffer is filled with repeated copies of:
`Seed (4B) || Your Discriminator (4B) || Secret Key (raw bytes, no length prefix or NUL) || Counter (1B, incrementing from 0)`
(with the final partial copy truncated to fill the remaining buffer), followed by `randinit()` and `isaac()` generating 256-entry pages of 32-bit values.

Reference test vector (Tables 1-2):

- `Seed = 0x0bfd5eed`, `Y-Disc = 0x4002d15c`, `Secret Key = "RFC5880June"`, `Counter = 0..50`
- First 8 `Auth Key` outputs (seq `0..7`): `9af65d83`, `44355d56`, `9334074e`, `b643ef59`, `74d659f1`, `8966dc56`, `a1f6f9bc`, `21895a46`.

## 4. Operational Rules & Page Flipping (Sections 7, 9, 11-12)

1. **Session Start:** Sessions MUST begin with `Opt. Mode = 1` (MCI). The first `Up` packet MUST use `Opt. Mode = 1` until the peer confirms `Up` via MCI.
2. **Receive Validation (`Opt. Mode = 2`):** Discard if Auth Section missing, `Auth Type` not `7` or `8`, unknown `Auth Key ID`, `Auth Len != 16`, `Sequence Number` outside `[bfd.RcvAuthSeq + 1, bfd.RcvAuthSeq + 3 * Detect Mult]` (mod 2^32 when `bfd.AuthSeqKnown == 1`), mismatched `Seed` once `bfd.MetKeyIsaacRcvKeyKnown == true`, or mismatched `Auth Key`.
3. **Destructive Page Protection:** Because `isaac()` overwrites the current page, receivers MUST save a copy of ISAAC state before advancing to a new page during packet validation and restore it if validation fails. Keeping a precomputed next page asynchronously in the background is RECOMMENDED.
4. **Packet Loss Limit:** Losing more than 512 packets is unsupported; implementations MUST bound `Detect Mult` accordingly.
5. **Temporary Return to MCI:** Periodic MCI Poll sequences (RFC 9985 Section 5) keep incrementing `Sequence Number` meticulously without re-seeding ISAAC; ISAAC pages continue advancing to stay aligned with sequence numbers.

## 5. YANG Module & IANA (Sections 13-14)

- **Module:** `ietf-bfd-met-keyed-isaac@2026-06-19.yang` (YANG 1.1)
- **Namespace:** `urn:ietf:params:xml:ns:yang:ietf-bfd-met-keyed-isaac`
- **Prefix:** `bfd-mki`
- **Identities (derived from `key-chain:crypto-algorithm`, RFC 8177):**
  - `optimized-md5-meticulous-keyed-isaac`
  - `optimized-sha1-meticulous-keyed-isaac`
- **IANA:** Assigns BFD Auth Types `7` and `8`, XML namespace URI, and YANG module name.

## 6. Security Considerations (Section 15)

- ISAAC is explicitly scoped as tolerable only for this BFD keepalive use case and unsuitable for other IETF protocols; hardware-accelerated AES-OFB or ChaCha20 are preferred where available.
- Local discriminators, initial `bfd.XmitAuthSeq`, and `Seed` SHOULD be generated from a non-ISAAC CSPRNG and MUST NOT share an ISAAC instance keyed with any BFD session secret key.
- Distinct vs. shared secret keys between MCI and LCI are operator policy; implementations are RECOMMENDED to permit distinct keys per mode for a given `Auth Key ID`.

## 7. Implementation Checklist

- [ ] Implement Auth Types `7` (MD5+ISAAC) and `8` (SHA-1+ISAAC) and verify against the Section 10 test vector (`0x0bfd5eed` / `0x4002d15c` / `RFC5880June`).
- [ ] Enforce 16-byte ISAAC Format validation and state-snapshot rollback on failed page-advance checks.
- [ ] Precompute the next 256-entry ISAAC page asynchronously off the BFD fast path.
- [ ] Source `Seed`, `LocalDiscr`, and initial `XmitAuthSeq` from an independent non-ISAAC CSPRNG.
- [ ] Implement `ietf-bfd-met-keyed-isaac@2026-06-19.yang` key-chain identities.
