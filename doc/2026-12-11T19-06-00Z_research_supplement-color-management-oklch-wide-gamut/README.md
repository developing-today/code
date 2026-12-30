# Research Supplement: Color Management, Wide-Gamut Displays, and Perceptually Uniform Palettes (Track F: F37-F39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track F (F37 CSS Color Level 4 and Oklab/OKLCH perceptual uniformity, F38 WCAG 2.2 contrast invariants across light/dark themes, F39 Display P3 gamut mapping and linear-light blending in Rust linebender/color)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID's UI themes, user-customizable space accents, and data-visualization palettes run across sRGB monitors and wide-gamut Display P3 laptops/phones where naive HSL shifts produce unreadable contrast and muddy gradients:

1. Why do sRGB HSL and HSV fail at perceptual uniformity, and how does Oklab/OKLCH fix predictable lightness and hue rotations?
2. How does CSS Color Level 4 specify wide-gamut color spaces (`display-p3`, `oklch`) and graceful gamut mapping onto sRGB displays?
3. How should Rust GPU compositors handle linear-light alpha blending and color-space conversions using crates like `linebender/color`?

## 2. Primary Source Findings

### 2.1 Oklab and OKLCH Perceptual Uniformity (F37)

HSL's "lightness" channel ignores human luminance perception: pure yellow (`hsl(60, 100%, 50%)`) looks vastly brighter than pure blue (`hsl(240, 100%, 50%)`), breaking programmatic theme generation. Bjorn Ottosson's Oklab (and its polar form OKLCH: Lightness `L`, Chroma `C`, Hue `H`) models perceptual lightness and hue linearity accurately with a fast 3x3 matrix + cube-root transform (see [A Perceptual Color Space for Image Processing (Oklab)](https://bottosson.github.io/posts/oklab/)).

- **Predictable accent palettes**: Holding `L` and `C` constant while rotating `H` in OKLCH produces distinct peer-cursor, tag, and chart colors that maintain near-identical perceived brightness and contrast against a background.

### 2.2 CSS Color Level 4 and WCAG 2.2 Contrast (F38)

CSS Color Level 4 standardizes `oklch()`, `oklab()`, `color(display-p3 r g b)`, and perceptual interpolation (`color-mix(in oklch, ...)`) natively in modern browsers (see [W3C CSS Color Module Level 4](https://www.w3.org/TR/css-color-4/)).

- **Accessibility contrast floor**: WCAG 2.2 requires at least `4.5:1` contrast ratio for normal body text and `3:1` for large text and non-text UI boundaries (see [W3C WCAG 2.2 Recommendation](https://www.w3.org/TR/WCAG22/)). Authoring design tokens in OKLCH lets theme engines clamp user-selected accent colors to safe `L` bounds automatically so dark and light themes preserve legibility.

### 2.3 Wide-Gamut Mapping and Rust `color` Crate (F39)

Blending sRGB-encoded pixels directly in gamma space produces dark fringes on anti-aliased text and color transitions; accurate compositors convert to linear-light (or Oklab for gradients) before blending and map out-of-gamut Display P3 colors smoothly into sRGB by reducing chroma (`C`) while preserving lightness (`L`) and hue (`H`).

- **Pure-Rust support**: Linebender's `color` crate provides `no_std`-friendly typed color spaces (`Srgb`, `LinearSrgb`, `DisplayP3`, `Oklab`, `Oklch`), CSS Color 4 parsing/serialization, and gamut clipping aligned with Vello and WebGPU pipelines (see [linebender/color Repository](https://github.com/linebender/color) and [color Crate Documentation](https://docs.rs/color/latest/color/)).

## 3. Comparative Summary

| Color Space             | Perceptual Lightness     | Gamut Coverage              | Primary Role in ID                               |
| ----------------------- | ------------------------ | --------------------------- | ------------------------------------------------ |
| sRGB / HSL              | Poor (hue-dependent)     | sRGB only                   | Legacy hex import/export only                    |
| OKLCH (CSS Color 4)     | High (uniform `L`)       | Unbounded (maps to P3/sRGB) | Theme tokens, user accents, peer cursors, charts |
| Linear sRGB / Linear P3 | Physical light intensity | sRGB / Display P3           | GPU shader alpha blending and antialiasing       |

## 4. Design Takeaways for ID

1. **Store theme tokens and user accent colors in OKLCH**: Compute hover, disabled, and dark-mode variants via deterministic `L`/`C` adjustments in OKLCH rather than brittle hex lookup tables.
2. **Enforce automated WCAG contrast checks on generated palettes**: Clamp user-chosen space/tag accents so foreground/background pairs always satisfy WCAG 2.2 AA (`4.5:1` body text, `3:1` UI components) across both light and dark modes.
3. **Adopt `linebender/color` for native Rust color pipelines**: Share one CSS Color 4-compatible model across web CSS tokens and native GPU compositors, performing alpha blending in linear light and gamut mapping by chroma reduction.

## 5. References

1. [W3C CSS Color Module Level 4](https://www.w3.org/TR/css-color-4/)
2. [A Perceptual Color Space for Image Processing (Oklab)](https://bottosson.github.io/posts/oklab/)
3. [W3C Web Content Accessibility Guidelines (WCAG) 2.2](https://www.w3.org/TR/WCAG22/)
4. [linebender/color GitHub Repository](https://github.com/linebender/color)
5. [color Crate Documentation](https://docs.rs/color/latest/color/)
   | Color Space | Perceptual Lightness | Gamut Coverage | Primary Role in ID |
   | --- | --- | --- | --- |
   | sRGB / HSL | Poor (hue-dependent) | sRGB only | Legacy hex import/export only |
   | OKLCH (CSS Color 4) | High (uniform `L`) | Unbounded (maps to P3/sRGB) | Theme tokens, user accents, peer cursors, charts |
   | Linear sRGB / Linear P3 | Physical light intensity | sRGB / Display P3 | GPU shader alpha blending and antialiasing |
