# Research Supplement: RFC 3597 -- Handling of Unknown DNS Resource Record (RR) Types (E622-E624)

- **Batch / Track**: `21513-b469` / Track E (`E622-E624`)
- **Primary Sources**:
  - IETF RFC 3597: Handling of Unknown DNS Resource Record (RR) Types (`https://www.rfc-editor.org/info/rfc3597/`)
  - RFC 3597 Full Text Mirror (`https://pike.lysator.liu.se/docs/ietf/rfc/35/rfc3597.xml`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Forward-Compatibility Goal

RFC 3597 (A. Gustafsson, September 2003, Standards Track; updated by RFCs 4033, 4034, 4035, 5395, 6195, 6895) specifies how DNS authoritative servers, secondary servers, and caching resolvers must handle **unknown Resource Record (RR) types** so that new DNS record types can be deployed across the Internet without upgrading every intermediate nameserver.

An **RR of unknown type** is an RR whose RDATA format is unknown to the local DNS implementation (for that type/class pair) and whose type is neither an assigned QTYPE/Meta-TYPE nor in the QTYPE/Meta-TYPE reserved range.

## 2. Core Protocol Rules

1. **Opaque Binary Transparency**: Servers and resolvers `MUST` treat the RDATA of unknown RR types as unstructured binary octets, storing and forwarding them without modification. Even for known RR types, servers `MUST` preserve exact RDATA (including domain-name character case where compression does not apply) so equality and DNSSEC signatures match across mixed-version servers.
2. **Domain Name Compression Boundary**: Only the **"well-known" RR types defined in RFC 1035** may use domain-name compression inside RDATA. Newly defined RR types must not rely on RDATA compression, ensuring servers unaware of their internal schema never corrupt embedded pointers.
3. **Generic Master-File Text Representation**: RFC 3597 defines a universal text syntax using `TYPE<n>`, `CLASS<n>`, and `\# <rdlength> <hex-bytes>`:
   ```text
   a.example.  CLASS32 TYPE731 \# 6 abcd ( ef 01 23 45 )
   b.example.  HS      TYPE62347 \# 0
   e.example.  IN      A       \# 4 0A000001
   ```
4. **Bitwise Equality Comparison**: For protocols such as DNS Dynamic Update (RFC 2136), two RRs of the same unknown type are equal if and only if their RDATA is **bitwise equal**.
5. **Additional Section Processing**: Unknown RR types trigger **no** additional section processing; any future RR type's additional section processing `MUST` be optional because older servers cannot perform it.

## 3. Specification and Design Implications for `developing-today/code`

1. **Forward-Compatible Wire Framing**: Extensible binary protocols should isolate unknown record/extension payloads as length-prefixed opaque blobs, forbidding cross-payload pointer compression for post-v1 types so intermediaries can relay and hash them losslessly.
2. **Canonical Fallback Serialization**: Providing a deterministic `TYPE<n> \# <len> <hex>` textual fallback lets tooling round-trip unknown schemas without silent data loss.
