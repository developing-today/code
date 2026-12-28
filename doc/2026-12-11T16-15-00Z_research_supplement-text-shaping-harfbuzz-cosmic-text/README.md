# Research Supplement: Complex Text Shaping, Pure-Rust Layout, and Unicode BiDi/Line Breaking (Track F: F28-F30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track F (F28 HarfBuzz OpenType shaping, F29 cosmic-text and Parley pure-Rust rich text layout, F30 Unicode UAX #9 BiDi and UAX #14 line breaking)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Native GPU-rendered ID shells cannot rely on naive codepoint-to-glyph monospace grids once users author multilingual notes, right-to-left scripts, emoji sequences, or mixed-weight typography:

1. Why is OpenType shaping (HarfBuzz / `rustybuzz`) mandatory even for Latin ligatures and kerning, and essential for Arabic, Devanagari, and emoji ZWJ sequences?
2. How do pure-Rust layout libraries (`cosmic-text` and Linebender `parley`) coordinate font discovery, fallback chains, and multi-line cursor hit-testing?
3. How do Unicode UAX #9 (Bidirectional Algorithm) and UAX #14 (Line Breaking Algorithm) interact with text selection and caret navigation?

## 2. Primary Source Findings

### 2.1 OpenType Text Shaping with HarfBuzz (F28)

HarfBuzz is the industry-standard OpenType shaping engine converting Unicode character runs and font tables (`GSUB`, `GPOS`) into positioned glyph IDs and advances (see [HarfBuzz Documentation](https://harfbuzz.github.io/)).

- **Cluster mapping**: Because one or more Unicode scalar values can map to multiple reordered glyphs (or vice versa in ligatures), HarfBuzz emits cluster indices linking visual glyphs back to logical UTF-8 byte offsets for accurate cursor placement and selection highlighting.
- **Font feature control**: Applications can toggle tabular numerals (`tnum`), programming ligatures (`calt`), and bold/variable font axes (`wght`) without swapping layout engines.

### 2.2 Pure-Rust Text Layout: `cosmic-text` and `parley` (F29)

Two pure-Rust libraries assemble shaping, font fallback, and paragraph wrapping for native Rust shells:

- **`cosmic-text`** (see [pop-os/cosmic-text Repository](https://github.com/pop-os/cosmic-text)): Bundles `fontdb` system font discovery, `rustybuzz` shaping, `swash` glyph rasterization, BiDi reordering, and a built-in multi-line editor buffer suitable for terminal and desktop UI apps.
- **`parley`** (see [linebender/parley Repository](https://github.com/linebender/parley)): Focuses on decoupled, renderer-agnostic rich text layout (inline boxes, mixed styles, variable font axes) designed to pair cleanly with GPU vector renderers such as Vello and accessibility trees such as AccessKit.

### 2.3 Unicode UAX #9 BiDi and UAX #14 Line Breaking (F30)

Correct multilingual wrapping and cursor movement require two Unicode Standard Annexes:

- **UAX #9 (Unicode Bidirectional Algorithm)** (see [Unicode UAX #9](https://www.unicode.org/reports/tr9/)): Resolves embedding levels and visual display order when right-to-left scripts (Arabic, Hebrew) appear inside left-to-right paragraphs, requiring split selection highlights for logically contiguous spans.
- **UAX #14 (Unicode Line Breaking Algorithm)** (see [Unicode UAX #14](https://www.unicode.org/reports/tr14/)): Defines mandatory and allowed break opportunities across Western punctuation, CJK ideographs (which break without spaces), and non-breaking glue characters.

## 3. Comparative Summary

| Layer / Crate | Scope                                | Implementation            | Strengths                                    | Primary Trade-Off                                           |
| ------------- | ------------------------------------ | ------------------------- | -------------------------------------------- | ----------------------------------------------------------- |
| HarfBuzz      | Glyph shaping (`GSUB`/`GPOS`)        | C++ (or `rustybuzz` port) | Complete OpenType + complex scripts          | Does not handle line wrapping or font fallback              |
| `cosmic-text` | End-to-end shaping + layout + raster | Pure Rust                 | Batteries-included buffer and font fallback  | Tighter coupling between buffer and layout cache            |
| `parley`      | Rich-text layout engine              | Pure Rust                 | Renderer-agnostic, inline boxes, rich styles | Requires pairing with separate rasterizer/renderer          |
| UAX #9 & #14  | BiDi + line-break specifications     | Standard algorithms       | Correct multilingual selection and wrapping  | Adds split-highlight and visual-vs-logical caret complexity |

## 4. Design Takeaways for ID

1. **Preserve UTF-8 cluster offsets through the entire shaping pipeline**: Cursor hit-testing and collaborative CRDT selections depend on mapping visual glyph positions back to logical byte offsets.
2. **Ensure bold and italic font weights resolve through a real font-fallback chain**: Avoid synthetic faux-bolding when a proper weight face or variable `wght` axis is available.
3. **Cache shaped line layouts per paragraph**: Reshaping only dirty paragraphs keeps 60-120 Hz scrolling smooth on large documents.

## 5. References

1. [HarfBuzz Documentation](https://harfbuzz.github.io/)
2. [pop-os/cosmic-text Repository](https://github.com/pop-os/cosmic-text)
3. [linebender/parley Repository](https://github.com/linebender/parley)
4. [Unicode UAX #9: Bidirectional Algorithm](https://www.unicode.org/reports/tr9/)
5. [Unicode UAX #14: Line Breaking Algorithm](https://www.unicode.org/reports/tr14/)
   | Layer / Crate | Scope | Implementation | Strengths | Primary Trade-Off |
   | --- | --- | --- | --- | --- |
   | HarfBuzz | Glyph shaping (`GSUB`/`GPOS`) | C++ (or `rustybuzz` port) | Complete OpenType + complex scripts | Does not handle line wrapping or font fallback |
   | `cosmic-text` | End-to-end shaping + layout + raster | Pure Rust | Batteries-included buffer and font fallback | Tighter coupling between buffer and layout cache |
   | `parley` | Rich-text layout engine | Pure Rust | Renderer-agnostic, inline boxes, rich styles | Requires pairing with separate rasterizer/renderer |
   | UAX #9 & #14 | BiDi + line-break specifications | Standard algorithms | Correct multilingual selection and wrapping | Adds split-highlight and visual-vs-logical caret complexity |
