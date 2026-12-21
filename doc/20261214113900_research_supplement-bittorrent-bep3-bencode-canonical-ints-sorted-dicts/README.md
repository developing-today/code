# Research Supplement: BitTorrent BEP 3 Bencode -- Canonical Integers, Byte Strings & Sorted Dictionaries

- **Batch**: `21513-b156` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C205`-`C207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the bencoding wire-format specification in [BitTorrent BEP 3 (The BitTorrent Protocol Specification)](https://www.bittorrent.org/beps/bep_0003.html), covering its four data types, strict canonical integer rules, raw-byte dictionary key sorting, and security/parser-hardening requirements.

## 2. Four Self-Delimiting Wire Types (`C205`)

Bencode defines exactly four composable types -- with no whitespace, no comments, no booleans, and no floating-point numbers:

- **Byte strings**: Base-10 byte length prefix, followed by `:`, followed by exact raw bytes (for example, `4:spam` -> `'spam'`). Because strings are binary-safe, arbitrary byte sequences (such as piece hashes) require no escaping.
- **Integers**: `'i'`, followed by an optional `'-'` and base-10 digits, terminated by `'e'` (for example, `i3e`, `i-3e`, `i0e`). BEP 3 places no fixed bit-width upper limit on integers.
- **Lists**: `'l'`, followed by zero or more bencoded elements, terminated by `'e'` (for example, `l4:spam4:eggse`).
- **Dictionaries**: `'d'`, followed by alternating bencoded string keys and bencoded values, terminated by `'e'` (for example, `d3:cow3:moo4:spam4:eggse`).

## 3. Canonical Encoding Rules and Deterministic Hashing (`C206`)

Bencode is designed so every logical value has a single canonical byte representation (critical because BitTorrent computes the `info_hash` directly over the raw bencoded `info` dictionary):

- **Strict integer canonicality**: `i-0e` is invalid, and all encodings with a leading zero (such as `i03e` or `i-03e`) are invalid, except `i0e` itself.
- **Raw-byte lexicographical key order**: Dictionary keys MUST be byte strings and MUST appear in strictly sorted order compared as raw unsigned byte sequences -- not locale-dependent or case-insensitive alphanumeric order.
- **No duplicate keys**: Re-encoding a non-canonical dictionary or one with duplicate keys alters the serialized bytes and invalidates content-addressed hashes.

## 4. Parser Hardening and Ambiguity Hazards (`C207`)

- **Unbounded nesting & integer width**: Because BEP 3 specifies neither a maximum nesting depth nor a maximum integer width, defensive decoders MUST enforce explicit recursion-depth limits, maximum byte-string lengths, and integer-range checks to prevent stack overflow or memory exhaustion on untrusted inputs.
- **Trailing bytes**: Decoders consuming a single top-level bencoded document SHOULD reject unexpected trailing bytes after the root value closes.

## 5. Actionable Engineering & Lint Takeaways

1. **Reject non-canonical integers (`i-0e`, `i01e`) and unsorted or duplicate dictionary keys at decode time**: Silent normalization breaks hash verification against raw peer bytes.
2. **Preserve raw dictionary slices when verifying cryptographic hashes**: Never decode-and-reencode an untrusted structure before hashing unless strict canonicality was already verified.
3. **Always bound recursion depth and declared string lengths**: Prevent OOM and stack-overflow DoS from crafted `l` chains or huge length prefixes.

## 6. References

- [BitTorrent.org: BEP 3 -- The BitTorrent Protocol Specification](https://www.bittorrent.org/beps/bep_0003.html)
