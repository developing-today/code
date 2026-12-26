# Research Supplement: RFC 7541 -- HPACK Header Compression for HTTP/2

- **Batch**: `21513-b113` (`code-producer-seat`)
- **Track / Cells**: Track C (`C148`-`C150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the HTTP/2 header compression wire format, indexing table lifecycle, and compression-oracle mitigations specified in [RFC 7541: HPACK -- Header Compression for HTTP/2](https://httpwg.org/specs/rfc7541.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Unified Index Address Space & FIFO Dynamic Table

- **Header List Semantics**: Treats HTTP headers as an ordered list of name-value octet sequences allowing duplicates; decoders MUST preserve header order. Request and response dynamic tables are completely independent contexts.
- **Static + Dynamic Address Space**: Indices `1..s` reference the predefined static table (61 common HTTP/2 pseudo-headers and fields in Appendix A). Indices `> s` reference the FIFO dynamic table (`s+1` is newest; highest index is oldest). Indices exceeding `s + k` MUST trigger a decoding error.
- **Bounded Memory & 32-Octet Overhead**: Each dynamic table entry's size is `len(name) + len(value) + 32` octets (the 32-octet constant models two 64-bit pointers and two 64-bit reference counters). Before inserting a new entry, oldest entries are evicted until the table fits within the negotiated maximum size; inserting an entry larger than the maximum size empties the table without error. Duplicate entries in the dynamic table are permitted and MUST NOT be treated as errors.

### 2.2 Literal Representations, Static Huffman & CRIME Mitigation

- **Three Literal Forms (Section 6.2)**:
  1. **Incremental Indexing** (`01xxxxxx`): Appends header to decoded list and inserts it at the head of the dynamic table.
  2. **Without Indexing** (`0000xxxx`): Appends header without modifying the dynamic table.
  3. **Never Indexed** (`0001xxxx`): Appends header without indexing AND instructs intermediaries that this field MUST NEVER be indexed when re-encoded.
- **CRIME Mitigation (Section 7)**: Unlike SPDY's DEFLATE compression (vulnerable to CRIME cross-field length oracle attacks), HPACK uses a **static** Huffman code (Appendix B) plus explicit encoder-controlled table indexing. Marking high-entropy or sensitive header values (such as cookies or authorization tokens) as **Never Indexed** prevents probing attacks against shared dynamic table state.

## 3. Architecture & Operational Guardrails

| Hazard                                             | Root Cause                                                                                                        | Guardrail                                                                                                                                         |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Cross-origin compression oracle (CRIME-style leak) | Indexing sensitive headers (`Authorization`, `Cookie`) alongside attacker-controlled headers in the dynamic table | Encode sensitive headers using RFC 7541 Section 6.2.3 **Never Indexed** literals (`0001xxxx`)                                                     |
| Unbounded decoder memory exhaustion (HPACK bomb)   | Accepting arbitrary dynamic table growth or repeated small-index expansions                                       | Enforce `SETTINGS_HEADER_TABLE_SIZE` bounds with 32-octet per-entry accounting and cap decoded header list size (`SETTINGS_MAX_HEADER_LIST_SIZE`) |
| Stream desynchronization / decoding error          | Processing HTTP/2 header blocks out of connection order                                                           | Decode HPACK header blocks strictly in wire arrival order across the single connection-scoped dynamic table                                       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7541: HPACK -- Header Compression for HTTP/2](https://httpwg.org/specs/rfc7541.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cross-origin compression oracle (CRIME-style leak) | Indexing sensitive headers (`Authorization`, `Cookie`) alongside attacker-controlled headers in the dynamic table | Encode sensitive headers using RFC 7541 Section 6.2.3 **Never Indexed** literals (`0001xxxx`) |
  | Unbounded decoder memory exhaustion (HPACK bomb) | Accepting arbitrary dynamic table growth or repeated small-index expansions | Enforce `SETTINGS_HEADER_TABLE_SIZE` bounds with 32-octet per-entry accounting and cap decoded header list size (`SETTINGS_MAX_HEADER_LIST_SIZE`) |
  | Stream desynchronization / decoding error | Processing HTTP/2 header blocks out of connection order | Decode HPACK header blocks strictly in wire arrival order across the single connection-scoped dynamic table |
