# Research Supplement: Track D (D904-D906) -- RFC 9736 BMP Peer Up Message Namespace

- **Batch**: `21513-b683` (`primary-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9736: The BGP Monitoring Protocol (BMP) Peer Up Message Namespace](https://www.rfc-editor.org/info/rfc9736/) (Proposed Standard, March 2025; J. Scudder, P. Lucente; GROW WG)
- **Updates**: RFC 7854 (BMP), RFC 8671 (BMP Adj-RIB-Out), RFC 9069 (BMP Local RIB)
- **Related Standards**: RFC 1213 (MIB-II)

## 1. Executive Summary

RFC 9736 resolves a long-standing protocol extensibility bottleneck in the BGP Monitoring Protocol (BMP, RFC 7854) by splitting the shared TLV namespace between `Initiation` messages and `Peer Up` Notification messages into two independent IANA registries. While remaining 100% backward-compatible with compliant implementations of RFC 7854, RFC 8671, and RFC 9069, the separation prevents future Peer Up telemetry extensions from colliding with Initiation-only system descriptors (`sysDescr`, `sysName`) and clarifies length-delimited UTF-8 string TLV semantics.

## 2. Normative Protocol & Registry Split (D904)

### 2.1 Length-Delimited UTF-8 String TLVs (Section 2)

- A String TLV carries a free-form sequence of UTF-8 characters whose byte length is strictly determined by the 2-byte `Information Length` field.
- Strings do NOT require NULL termination (or any sentinel character); when multiple String TLVs appear in a message, their ordering MUST be preserved when reported.

### 2.2 Initiation vs. Peer Up Information TLVs (Sections 3.1-3.3)

- **Initiation Information TLV** (renamed from RFC 7854 Section 4.4 "Information TLV", used exclusively in Initiation messages):
  - `Type = 0`: String (administratively assigned UTF-8, ordering preserved).
  - `Type = 1`: `sysDescr` (ASCII matching MIB-II `sysDescr`, RFC 1213).
  - `Type = 2`: `sysName` (ASCII matching MIB-II `sysName`, RFC 1213).
  - `Type = 3, 4, 65535`: Reserved in the Initiation registry to prevent re-use of legacy Peer Up codepoints.
- **Peer Up Information TLV** (new independent format in Section 3.3, 2-byte Type + 2-byte Length + variable Value):
  - `Type = 0`: String (repeatable; ordering MUST be preserved).
  - `Type = 1, 2, 65535`: Reserved to prevent collision with Initiation's `sysDescr`/`sysName`.
  - `Type = 3`: `VRF/Table Name` (UTF-8 string, 1 to 255 bytes, matching the VRF or table/RD instance name; migrated from RFC 9069).
  - `Type = 4`: `Admin Label` (free-form UTF-8 string, length-delimited; migrated from RFC 8671).

### 2.3 IANA Registration Procedures (Section 4)

RFC 9736 creates the `BMP Peer Up Message TLVs` registry and renames `BMP Initiation and Peer Up Information TLVs` to `BMP Initiation Information TLVs`:

- `0, 3-32767`: Standards Action
- `32768-65530`: First Come First Served
- `65531-65534`: Experimental
- `1-2, 65535`: Reserved

## 3. Backward-Compatible Namespace Migration Pattern (D905)

RFC 9736 illustrates a clean zero-breakage evolution pattern for wire protocols that initially over-shared a TLV registry:

1. **Reserve Legacy Cross-Over Codepoints**: Marking `1-2` Reserved in Peer Up and `3-4` Reserved in Initiation guarantees that legacy parsers reading either message type cannot misinterpret newly allocated TLVs.
2. **Preserve Ordering Guarantees**: Explicitly stating that repeated `Type = 0` String TLVs MUST preserve order eliminates silent telemetry corruption in collectors that map TLVs into unordered hash maps.
3. **Explicit Length Bounds**: Constraining `VRF/Table Name` to `1..255` UTF-8 bytes while allowing unbounded (16-bit length) free-form `Admin Label` strings gives decoders concrete validation bounds.

## 4. Relevance to `developing-today/code` (`pkgs/id`) (D906)

1. **Per-Message-Type Extension Registries**: In `pkgs/id` wire and control-plane schemas (such as handshake vs. session-event frames), giving each message type its own typed extension namespace from day one avoids the exact coupling RFC 9736 had to unwind.
2. **Order-Preserving Repeated Metadata**: Telemetry and admission metadata decoders should preserve insertion order for repeatable string/tag TLVs rather than collapsing them into unordered sets or overwriting earlier keys.
3. **Tombstone Reservation on Schema Splits**: When splitting an existing shared enum or tag space in `pkgs/id`, permanently reserving the migrated discriminants on both sides ensures wire-level compatibility with older clients.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, all TLV type numbers and registry ranges match RFC 9736 Sections 3-4, and the file introduces no broken links or non-ASCII characters.
