# RFC 9741: Concise Data Definition Language (CDDL): Additional Control Operators for the Conversion and Processing of Text

## Metadata

- **Specification**: IETF RFC 9741 (Proposed Standard, Internet Standards Track)
- **Publication Date**: March 2025
- **Author**: C. Bormann (Universitaet Bremen TZI)
- **Working Group / Area**: Concise Binary Object Representation Maintenance and Extensions (CBOR) / Applications and Real-Time Area (ART)
- **Publication Stream**: IETF
- **DOI**: `10.17487/RFC9741`
- **Canonical Reference**: https://www.rfc-editor.org/info/rfc9741/
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9741 extends the Concise Data Definition Language (CDDL, RFC 8610; previously extended by RFC 9090 and RFC 9165) by registering 14 generally applicable control operators for modeling text conversions of byte strings, decimal integers, printf-formatted strings, embedded JSON values, and array-based string concatenation.

In CDDL control expressions `target .op controller`, `t` denotes the left-hand-side target type and `c` denotes the right-hand-side controller type. Requirement keywords follow BCP 14 (RFC 2119, RFC 8174); regular expressions follow I-Regexp (RFC 9485).

## 2. Summary of Registered Control Operators

| Operator       | Target (`t`)      | Controller (`c`) | Purpose / Reference                                                     |
| -------------- | ----------------- | ---------------- | ----------------------------------------------------------------------- |
| `.b64u`        | `text`            | `bytes`          | Base64url, no padding (RFC 4648 Section 5)                              |
| `.b64u-sloppy` | `text`            | `bytes`          | Base64url, no padding, sloppy trailing bits (RFC 4648 Section 5)        |
| `.b64c`        | `text`            | `bytes`          | Base64 classic, with padding (RFC 4648 Section 4)                       |
| `.b64c-sloppy` | `text`            | `bytes`          | Base64 classic, with padding, sloppy trailing bits (RFC 4648 Section 4) |
| `.b32`         | `text`            | `bytes`          | Base32, no padding (RFC 4648 Section 6)                                 |
| `.h32`         | `text`            | `bytes`          | Base32 with Extended Hex alphabet, no padding (RFC 4648 Section 7)      |
| `.hex`         | `text`            | `bytes`          | Base16 (hex), either case (RFC 4648 Section 8)                          |
| `.hexlc`       | `text`            | `bytes`          | Base16 (hex), lowercase only (RFC 4648 Section 8)                       |
| `.hexuc`       | `text`            | `bytes`          | Base16 (hex), uppercase only (RFC 4648 Section 8)                       |
| `.b45`         | `text`            | `bytes`          | Base45 encoding (RFC 9285)                                              |
| `.base10`      | `text`            | `int`            | Base-10 (decimal) integer without leading zeros                         |
| `.printf`      | `text`            | `array`          | C23 printf-style formatted text representation                          |
| `.json`        | `text`            | `any`            | Embedded JSON text (STD 90 / RFC 8259)                                  |
| `.join`        | `text` or `bytes` | `array`          | Concatenate array of string components                                  |

## 3. Text Conversion Operators

### 3.1 Byte-String Encodings (Section 2.1)

Used to model binary structures transported as encoded text, e.g.:

```cddl
signature-for-json = text .b64u signature
signature = bytes .cbor COSE_Sign1
```

- **Strict Alphabet and Padding Rules**: RFC 9741 is intentionally opinionated: it omits padded base64url, padded base32/base32hex, and unpadded classic base64 because those combinations typically arise only in error. Unlike CDDL's `b64` literal prefix (which accepts both alphabets), `.b64u` and `.b64c` strictly match only their respective alphabets.
- **Sloppy Variants**: `.b64u-sloppy` and `.b64c-sloppy` skip validation that non-significant trailing padding bits are zero (relaxing RFC 4648 Section 4). No sloppy variants are defined for Base32 or Base45 (RFC 9285 forbids sloppy Base45).

### 3.2 Decimal Integers: `.base10` (Section 2.2)

Models text strings carrying base-10 integers, such as YANG-JSON 64-bit integers (RFC 7951):

```cddl
yang-json-sid = text .base10 (0..9223372036854775807)
```

- Leading zeros are disallowed; matched numerals conform to I-Regexp `0|-?[1-9][0-9]*`, further constrained by the controller integer type.
- For other bases (hex, octal, binary) or zero-padded widths, use `.printf`.

### 3.3 Printf-Style Formatting: `.printf` (Section 2.3)

The controller is an array `[format_string, arg1, arg2, ...]` following C23 `printf` conversion semantics (ISO/IEC 9899:2024 Section 7.23.6.1, including `%b` and `%B` for binary):

- Length modifiers (paragraph 7) MUST NOT be included in the format string.
- Conversion specifiers `%p` and `%n` (paragraph 8) MUST NOT be included.
- `%s` interpolates a UTF-8 text string; `%c` represents a single Unicode scalar value as a UTF-8 character.
- Data items in the controller array may be non-literal CDDL ranges or types, e.g. `hexlabel<K> = text .printf (["0x%04x", K])` with `any_alg = hexlabel<1..20>`.

### 3.4 Embedded JSON Values: `.json` (Section 2.4)

Models complete JSON texts (STD 90 / RFC 8259) carried inside text strings, mapped into the CDDL/CBOR generic data model via the default JSON-to-CBOR conversion rules of RFC 8949 (STD 94) Section 6.2:

```cddl
embedded-claims = text .json claims
claims = {iss: text, exp: text}
```

- Application models requiring I-JSON interoperability (RFC 7493 Section 2, e.g., string-encoded large integers) must express those constraints on the right-hand controller type.
- `.json` does not constrain insignificant whitespace or map key ordering; JSON Text Sequences (RFC 7464) are not defined (`.jsonseq` is omitted).

## 4. Text Processing Operator: `.join` (Section 3.1)

Concatenates an array of strings (`text` or `bytes`) into a single string of the same kind as the first array element (an empty array matches either empty string, constrained by `t`).

```cddl
legacy-ip-address = text .join legacy-ip-address-elements
legacy-ip-address-elements = [bytetext, ".", bytetext, ".", bytetext, ".", bytetext]
bytetext = text .base10 byte
byte = 0..255
```

- Concatenation operates on the underlying byte sequences; if the target is `text`, the final concatenated byte sequence MUST be valid UTF-8 (individual input fragments need not be valid UTF-8 on their own).
- **Validator Guidance**: General `.join` validation is hard without a full parser. Specifications are advised to separate variable elements with constant marker strings that cannot appear inside variable elements. Validators are RECOMMENDED to support at least this marker-based subset (e.g., via marker scanning or capture-group I-Regexp per RFC 9485 Section 6).

## 5. IANA Considerations

IANA registered all 14 operators (`.b64u`, `.b64u-sloppy`, `.b64c`, `.b64c-sloppy`, `.b45`, `.b32`, `.h32`, `.hex`, `.hexlc`, `.hexuc`, `.base10`, `.printf`, `.json`, `.join`) in the **CDDL Control Operators** registry (`https://www.iana.org/assignments/cddl`) with reference `RFC 9741`.

## 6. Security Considerations

- Security considerations from RFC 8610 Section 5 apply to all CDDL models and tools.
- For byte-string encoding operators (Section 2.1), RFC 4648 Section 12 security considerations apply (including canonical encoding / malleable non-zero padding bits when using `-sloppy` variants).
- Validators compiling `.join` into regular expressions should account for RFC 9485 Section 8 regex security considerations (e.g., backtracking / ReDoS risks).

## 7. Conformance Checklist

- [ ] Enforce strict alphabet and padding rules for `.b64u`, `.b64c`, `.b32`, `.h32`, `.hex`/`.hexlc`/`.hexuc`, and `.b45`.
- [ ] Reject leading zeros in `.base10` and reject length modifiers, `%p`, and `%n` in `.printf`.
- [ ] Apply RFC 8949 Section 6.2 JSON-to-CBOR conversion semantics when validating `.json`.
- [ ] Validate final UTF-8 well-formedness on `text .join` outputs and support marker-based `.join` decomposition.
