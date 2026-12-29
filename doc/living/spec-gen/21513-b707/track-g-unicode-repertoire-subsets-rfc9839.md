# Track G (G934-G936): Unicode Character Repertoire Subsets (RFC 9839)

- **Source**: [RFC 9839](https://www.rfc-editor.org/info/rfc9839/) (Proposed Standard, August 2025, ART Area; T. Bray, P. Hoffman)
- **Batch / Seat**: `21513-b707` / `primary-producer-seat`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Normative Scope & Problematic Code Points

RFC 9839 defines three increasingly restrictive Unicode code point subsets for protocols and data formats (JSON, I-JSON, CBOR, YAML, XML) to exclude problematic code points while remaining independent of future Unicode character assignments (1,114,112 total code points in `U+0000..U+10FFFF`, BCP 18 / RFC 2277 UTF-8 baseline).

- **Surrogates (2,048 code points)**: `U+D800..U+DFFF` (high and low surrogates). Valid only in UTF-16 pairs; forbidden in UTF-8 (Unicode Section 3.9.3).
- **Control Codes (65 code points)**: C0 (`U+0000..U+001F`), `DEL` (`U+007F`), and C1 (`U+0080..U+009F`).
  - _Useful Controls_: `U+0009` (TAB), `U+000A` (LF), `U+000D` (CR).
  - _Legacy Controls_: All other C0, C1, and `DEL` code points.
- **Noncharacters (66 code points)**: `U+FDD0..U+FDEF` (32 code points) plus the final two code points of all 17 planes (`U+nFFFE`, `U+nFFFF` for `n = 0..10` hex).
- **Private-Use Code Points**: Excluded from the "problematic" classification (Unicode D49) because cooperating parties may assign them by private agreement.

## Three Recommended Subsets (ABNF)

1. **Unicode Scalars** (`unicode-scalar`): `%x0-D7FF / %xE000-10FFFF`. Excludes surrogates only (default for CBOR / RFC 8949); still permits legacy controls and noncharacters.
2. **XML Characters** (`xml-character`): `%x9 / %xA / %xD / %x20-D7FF / %xE000-FFFD / %x10000-10FFFF`. Excludes surrogates, legacy C0 controls, and BMP noncharacters `U+FFFE`/`U+FFFF`; still permits C1 controls, `DEL`, `U+FDD0..U+FDEF`, and astral noncharacters.
3. **Unicode Assignables** (`unicode-assignable`): Proper subset excluding all surrogates, all legacy controls (`C0` minus TAB/LF/CR, `DEL`, `C1`), `U+FDD0..U+FDEF`, and all 34 plane-end noncharacters (`%x9 / %xA / %xD / %x20-7E / %xA0-D7FF / %xE000-FDCF / %xFDF0-FFFD / %x10000-1FFFD / ... / %x100000-10FFFD`).

## Invariants & Security Handling

- **Data-Level Enforcement**: Restrictions apply to decoded data content, not wire escaping; JSON `\uXXXX` escapes (including unpaired surrogates or `\u0000`) cannot bypass subset validation.
- **No Silent Deletion**: Silently stripping ill-formed or disallowed code points is a security risk; receivers MUST either reject the input or replace problematic code points with `U+FFFD` (REPLACEMENT CHARACTER) per Unicode Section 3.2.
- **Human-Facing Identifiers**: RFC 9839 is a low bar; identifiers displayed to humans should additionally apply PRECIS (`RFC 8264` IdentifierClass/FreeformClass), IDNA, TR36, and TR55 controls.
- **IANA**: No IANA actions.
