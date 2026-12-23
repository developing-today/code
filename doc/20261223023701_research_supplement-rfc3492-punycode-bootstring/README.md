# RFC 3492: Punycode -- A Bootstring Encoding of Unicode for IDNA

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b564` (`offset-producer-seat`)
- **Cells**: `E748`, `E749`, `E750`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

RFC 3492 (published March 2003) defines **Punycode**, a Bootstring encoding that uniquely and reversibly transforms strings of Unicode code points into an ASCII-compatible encoding (ACE) subset permitted in Domain Name System (DNS) host name labels. Within Internationalized Domain Names in Applications (IDNA), Punycode encodes internationalized domain labels into ASCII labels without requiring changes to core DNS infrastructure.

## Core Design Principles

RFC 3492 specifies Bootstring and Punycode around six design goals:

1. **Completeness**: Every sequence of Unicode code points can be represented in the target ASCII subset.
2. **Uniqueness**: Each Unicode input maps to at most one valid Punycode output string, and vice versa.
3. **Reversibility**: Decoding any valid Punycode string recovers the exact original Unicode code point sequence with zero loss.
4. **Efficiency**: Encoded strings remain compact, adding minimal length overhead over the original label.
5. **Simplicity**: Both encoder and decoder algorithms are compact and straightforward to implement (RFC 3492 includes a reference C implementation).
6. **Readability**: Basic ASCII code points remain directly readable in the output rather than being obscured; only non-basic code points are delta-encoded.

## Bootstring Parameters for Punycode

Punycode instantiates the general Bootstring algorithm with the following normative constants (RFC 3492):

- `base = 36`: Digit alphabet `a-z` (values 0..25) and `0-9` (values 26..35), case-insensitive on decode.
- `tmin = 1`: Minimum generalized variable-length integer threshold.
- `tmax = 26`: Maximum generalized variable-length integer threshold.
- `skew = 38`: Bias adaptation skew factor.
- `damp = 700`: Initial bias adaptation damping factor (first delta only).
- `initial_bias = 72`: Initial threshold bias for variable-length digit encoding.
- `initial_n = 128` (`0x80`): First non-basic Unicode code point.
- `delimiter = 0x2D` (`'-'`): Separates copied basic ASCII characters from the encoded non-basic delta suffix.

## Encoding Mechanics & Operational Notes

- **Basic vs. Non-Basic Separation**: All basic ASCII characters (`< 0x80`) are copied verbatim in order to the output prefix. If at least one basic character is present, a literal hyphen (`'-'`) delimiter is appended before the variable-length delta sequence for non-basic code points.
- **Insertion-Order Delta Encoding**: Non-basic code points are encoded in ascending code point order as deltas encoding both the code point increment and insertion index, using generalized variable-length integers with adaptive bias (`adapt(delta, numpoints, firsttime)`).
- **ACE Prefix & DNS Scope**: IDNA prepends the ACE prefix (`xn--`) to Punycode-encoded labels when forming A-labels. Punycode applies only to domain labels; in internationalized email addresses, Punycode applies to the domain part while UTF-8 is used for internationalized local parts under EAI standards.
- **Security & Display**: Because visually similar Unicode characters (homoglyphs) can encode to distinct Punycode labels, user agents and security tools commonly display raw `xn--` Punycode forms when mixed-script or confusable labels are detected.

## Primary Sources

- [RFC 3492: Punycode -- A Bootstring encoding of Unicode for Internationalized Domain Names in Applications (IDNA)](https://www.rfc-editor.org/rfc/rfc3492.html)
- [RFC Editor: RFCs about Unicode](https://www.rfc-editor.org/subjects/unicode/)
