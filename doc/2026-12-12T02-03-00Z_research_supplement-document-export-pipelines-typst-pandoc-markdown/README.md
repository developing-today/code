# Track A Supplement (A55-A57): Document Export Pipelines (pulldown-cmark, Typst & Pandoc)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Document Model, Formats & Hypertext) -- `A55`, `A56`, `A57`
- **Created**: 2026-12-12T02:03:00Z

## 1. Scope & Motivation

Users authoring notes, technical specs, and collaborative notebooks in ID need
portable, deterministic exports -- clean HTML/Markdown for sharing, print-ready PDF
for archival and distribution, and DOCX/EPUB/LaTeX interoperability for external
ecosystems. Selecting the right parsing and typesetting stages determines export
speed, visual fidelity, and deployment weight.

## 2. Export Engine Comparison (`A55`)

| Tool / Crate         | Language & Architecture                                   | Primary Output Targets                    | Strengths                                                                                                           | Trade-offs                                                                                                 |
| -------------------- | --------------------------------------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **`pulldown-cmark`** | Pure Rust streaming pull parser (`Event` iterator)        | HTML, normalized Markdown, custom ASTs    | Zero-overhead streaming, CommonMark compliance + GFM tables/task-lists/footnotes, embeds directly in `id` binary    | Parsing/HTML layer only; does not perform print pagination or PDF layout                                   |
| **`Typst`**          | Pure Rust markup-based typesetting compiler               | PDF (and emerging HTML/SVG)               | Millisecond incremental compiles, modern programmable layout, single self-contained Rust engine (no TeX Live bloat) | Requires translating Markdown/ID blocks into Typst markup/templates                                        |
| **`Pandoc`**         | Haskell modular reader -> unified AST -> writer + filters | DOCX, EPUB, LaTeX, HTML, PDF, Slides, RST | Unmatched format breadth, CSL bibliography/citations, mature Lua/JSON filter ecosystem                              | Heavy external binary dependency; conversions from richer formats can be lossy across the intermediate AST |

Primary references:

- `pulldown-cmark` crate documentation: https://docs.rs/pulldown-cmark
- Typst official documentation: https://typst.app/docs/
- Typst language & layout reference: https://typst.app/docs/reference/
- Pandoc User's Guide: https://pandoc.org/MANUAL.html

## 3. Deterministic Export & Asset Bundling (`A56`)

Exports frequently break when documents reference local content-addressed blobs,
wiki-style backlinks, or relative images:

- **Offline Asset Resolution**: Resolve embedded `id` blob URLs into bundled local
  bytes (or self-contained data URIs for single-file HTML) before invoking the target
  exporter so exported PDFs/EPUBs never contain broken `localhost` links.
- **Lossy Conversion Transparency**: Because intermediate ASTs (such as Pandoc's)
  cannot represent every layout detail of every source format, document clearly which
  semantic elements (headings, tables, footnotes, math, code blocks) round-trip
  cleanly vs. degrade gracefully.
- **Deterministic Builds**: Pin export templates, font families, and explicit document
  timestamps so exporting the same revision twice yields reproducible output.

## 4. Layered Export Architecture for ID (`A57`)

1. **Tier 1 (Built-in, Zero External Deps)**: Use `pulldown-cmark` inside the `id`
   binary for instant HTML, sanitized fragment, and normalized CommonMark/GFM exports.
2. **Tier 2 (High-Speed Print / PDF)**: Target **Typst** (either via CLI or embedded
   Rust crate) with a clean Markdown-to-Typst emitter for fast, reproducible PDF
   generation without requiring a multi-gigabyte TeX distribution.
3. **Tier 3 (Optional Universal Interop)**: Offer optional **Pandoc** delegation for
   long-tail formats (DOCX, EPUB, LaTeX, Beamer) when installed in the host
   environment.
   | Tool / Crate | Language & Architecture | Primary Output Targets | Strengths | Trade-offs |
   | --- | --- | --- | --- | --- |
   | **`pulldown-cmark`** | Pure Rust streaming pull parser (`Event` iterator) | HTML, normalized Markdown, custom ASTs | Zero-overhead streaming, CommonMark compliance + GFM tables/task-lists/footnotes, embeds directly in `id` binary | Parsing/HTML layer only; does not perform print pagination or PDF layout |
   | **`Typst`** | Pure Rust markup-based typesetting compiler | PDF (and emerging HTML/SVG) | Millisecond incremental compiles, modern programmable layout, single self-contained Rust engine (no TeX Live bloat) | Requires translating Markdown/ID blocks into Typst markup/templates |
   | **`Pandoc`** | Haskell modular reader -> unified AST -> writer + filters | DOCX, EPUB, LaTeX, HTML, PDF, Slides, RST | Unmatched format breadth, CSL bibliography/citations, mature Lua/JSON filter ecosystem | Heavy external binary dependency; conversions from richer formats can be lossy across the intermediate AST |
