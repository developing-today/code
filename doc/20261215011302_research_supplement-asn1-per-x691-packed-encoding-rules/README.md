# Research Supplement: ITU-T X.691 ASN.1 Packed Encoding Rules (PER) -- `UPER`, `APER`, & Fragmentation

- **Batch**: `21513-b183` (`code-producer-seat`)
- **Track / Cells**: Track C (`C241`-`C243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [ITU-T Recommendation X.691 (ASN.1 Packed Encoding Rules)](https://www.itu.int/rec/dologin_pub.asp?lang=e&id=T-REC-X.691-200811-S!!PDF-E&type=items), [ISO/IEC 8825-2:2015](https://standards.iteh.ai/catalog/standards/iso/55387e6c-78b2-427f-91d5-c2e9062640c8/iso-iec-8825-2-2015), and [ASN.1 Encoding Rules Reference](https://en.wikipedia.org/wiki/ASN.1), covering schema-driven bit packing, aligned vs unaligned rules, and large length determinants.

## 2. Schema-Driven Packing: `UPER` vs `APER` & Canonical Variants (`C241`)

- **No wire tags**: Unlike BER/DER tag-length-value (TLV) encodings, PER relies on both encoder and decoder sharing the exact ASN.1 schema and subtypes constraints, omitting tags to achieve minimal wire size (widely used in telecom protocols and RDP/T.120).
- **Unaligned (`UPER`, OID `2.1.3.0.1`) vs Aligned (`APER`, OID `2.1.3.0.0`)**: `UPER` packs fields tightly at the bit level with no inter-field padding; `APER` inserts zero-bit padding to align selected fields on 8-bit octet boundaries for faster byte-oriented processing at the cost of slightly larger frames.
- **Canonical forms (`CPER-U`, `CPER-A`)**: Analogous to DER/CER for BER, Canonical PER (`2.1.3.1.1` unaligned and `2.1.3.1.0` aligned) eliminates encoding ambiguity so each abstract value has a single canonical bit sequence.

## 3. Constrained Whole Numbers & Length Determinants (`C242`)

- **Constraint-sensitive integer sizing (X.691 Section 10.5)**: Constrained whole numbers encode only the offset `value - lower_bound` using the minimum number of bits needed to represent the range `(upper_bound - lower_bound + 1)`.
- **Unconstrained and fragmented lengths (X.691 Section 10.9)**: When an unconstrained or large length determinant reaches `16K` (`16384`) or more items, PER fragments the payload into chunks of `16K` (`16384`), `32K` (`32768`), `48K` (`49152`), or `64K` (`65536`) items, followed by a terminal fragment strictly smaller than `16K` (or a zero-length terminator if the total is an exact multiple of `16K`).

## 4. Schema Evolution & Extension Markers (`C243`)

- **Extension bit sensitivity**: Because PER omits wire tags, changing a type constraint (for example, widening an `INTEGER` range or adding a field without an extension marker `...`) silently changes bit widths and breaks wire compatibility.
- **Root vs extension bounds**: Types carrying extension markers prefix values with an extension bit so decoders can skip unknown extension additions encoded as open-type length-prefixed octets.

## 5. Actionable Engineering Takeaways

1. **Freeze PER-visible constraints in protocol schemas**: Treat any edit to range bounds, `SIZE` constraints, or `OPTIONAL` field ordering as a wire-breaking change unless isolated behind an ASN.1 extension marker (`...`).
2. **Test `16K` boundary fragmentation explicitly**: Unit-test PER codecs at `16383`, `16384`, `65535`, and `65536` elements to verify fragment headers and zero-length end-of-message terminators.
3. **Prefer `CPER-U`/`CPER-A` when signing PER payloads**: Prevents malleable non-canonical encodings from invalidating detached signatures or hash digests.

## 6. References

- [ITU-T Recommendation X.691 -- ASN.1 Packed Encoding Rules (PER)](https://www.itu.int/rec/dologin_pub.asp?lang=e&id=T-REC-X.691-200811-S!!PDF-E&type=items)
- [ISO/IEC 8825-2:2015 -- Specification of Packed Encoding Rules (PER)](https://standards.iteh.ai/catalog/standards/iso/55387e6c-78b2-427f-91d5-c2e9062640c8/iso-iec-8825-2-2015)
- [ASN.1 Encoding Rules Overview (UPER, APER, CPER)](https://en.wikipedia.org/wiki/ASN.1)
