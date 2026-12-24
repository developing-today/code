# Research Supplement: Simple Binary Encoding (FIX SBE) -- Flyweight Wire Layout & Streaming Order

- **Batch**: `21513-b167` (`code-producer-seat`)
- **Track / Cells**: Track C (`C220`-`C222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Aeron / Real Logic Simple Binary Encoding documentation -- [Java Users Guide](https://github.com/aeron-io/simple-binary-encoding/wiki/Java-Users-Guide) and [FIX SBE XML Primer](https://github.com/aeron-io/simple-binary-encoding/wiki/FIX-SBE-XML-Primer) -- covering SBE's zero-copy flyweight codec pattern, message header framing, strict sequential block ordering, and XML schema extension attributes.

## 2. Message Header Framing & Zero-Copy Flyweights (`C220`)

- **Standard four-field header**: Every SBE message is preceded by a header identifying the codec and root block geometry:
  - `blockLength`: Byte length of the message's fixed-size root block before any repeating groups or variable-length data begin.
  - `templateId`: Identifier of the message template to follow.
  - `schemaId`: Identifier of the schema owning the template.
  - `version`: Schema version enabling backward/forward-compatible extension (`actingBlockLength` and `actingVersion` are passed directly when wrapping the message decoder).
- **Flyweight buffer wrapping**: Generated encoders and decoders reuse flyweight objects that wrap a direct byte buffer at a given `bufferOffset`, reading and writing primitive fields in place without heap allocations or intermediate object trees.

## 3. Strict Sequential Block Layout (`<field>` -> `<group>` -> `<data>`) (`C221`)

- **Mandatory schema section ordering**: Within every `<message>` definition in SBE XML, all fixed-length `<field>` declarations MUST precede all `<group>` declarations, and all `<group>` declarations MUST precede all `<data>` (variable-length) declarations.
- **Streaming cursor semantics**: Repeating groups (which may be nested arbitrarily deep, using a composite `dimensionType` containing `numInGroup` and `blockLength`, defaulting to `groupSizeEncoding`) and variable-length `<data>` fields (a composite of `length` + `varData`) advance an internal buffer cursor. Encoding or decoding groups or varData out of schema order causes undefined behavior or corrupt buffers, and total encoded length is only finalized once streaming completes.

## 4. XML Type System & `sinceVersion` Evolution (`C222`)

- **Presence & bitset encodings**: `<type>` definitions support `presence` values `constant`, `required` (default), or `optional`, plus `characterEncoding` (default single-byte US-ASCII) and bitset `<set>`/`<choice>` bit positions.
- **Versioned extension**: Fields and varData entries declare `sinceVersion` (default `0`), while `blockLength` in the wire header lets older decoders skip newly appended fixed root fields cleanly without losing alignment before repeating groups.

## 5. Actionable Engineering Takeaways

1. **Always pass `actingBlockLength` and `actingVersion` to decoders**: Hardcoding compiled block lengths breaks forward compatibility when newer producers append fields to the root block.
2. **Enforce strict encode/decode call order in wrapper APIs**: Because repeating groups and varData mutate internal buffer positions, encapsulate fluent SBE calls in small tested serializer helpers.
3. **Reuse flyweight encoder/decoder instances per thread**: Avoid allocating fresh codec objects per message on low-latency hot paths.

## 6. References

- [Simple Binary Encoding (SBE) Java Users Guide - `aeron-io/simple-binary-encoding`](https://github.com/aeron-io/simple-binary-encoding/wiki/Java-Users-Guide)
- [FIX SBE XML Primer - `aeron-io/simple-binary-encoding`](https://github.com/aeron-io/simple-binary-encoding/wiki/FIX-SBE-XML-Primer)
