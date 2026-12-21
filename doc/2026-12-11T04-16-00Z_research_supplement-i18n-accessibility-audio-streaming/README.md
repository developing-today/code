# Research Supplement: Accessibility, i18n/BiDi & Streaming Audio Blobs (Track I §5 & §6)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` (§5 _Accessibility & Internationalization (i18n / RTL)_ & §6 _Audio, Music Translatability & Streaming Media Blobs_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `I10` (WCAG 2.2 & WAI-ARIA 1.2 semantic lowering for `id-render`), `I11` (Unicode UAX #9 BiDi/RTL & Project Fluent community translation overlays), `I12` (Opus RFC 6716, W3C WebVTT captions & IETF Media over QUIC live audio)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track I §5 and §6 outlined an accessible per-platform degradation matrix for `Ui.roc` → `id-render` and a Track B blob/streaming architecture for VOD and live interactive audio. This supplement anchors those matrices in primary W3C, Unicode, Mozilla, and IETF specifications so `id-render` lowering rules and `media.manifest/1` schemas stay standards-compliant across web, terminal, and native clients.

## 2. Accessibility Lowering: WCAG 2.2 & WAI-ARIA 1.2 (`I10`)

Grounding `id-render/src/lower_semantic.rs` in [W3C WCAG 2.2](https://www.w3.org/TR/WCAG22/) and [W3C WAI-ARIA 1.2](https://www.w3.org/TR/wai-aria-1.2/):

1. **Semantic Roles & Live Regions**: Interactive `Ui.roc` nodes MUST lower to explicit ARIA roles (`button`, `dialog`, `grid`, `status`) with keyboard focus traversal (`WCAG 2.2` §2.1.1 Keyboard, §2.4.11 Focus Not Obscured) and `aria-live="polite"`/`"assertive"` announcements for asynchronous multiplayer state updates.
2. **Target Size & Non-Color Signifiers**: `WCAG 2.2` §2.5.8 (Target Size Minimum, `24×24 CSS px`) and §1.4.1 (Use of Color) mean TUI/web/GUI themes MUST preserve semantic focus rings and icon/text labels so state changes never rely solely on color.
3. **Graceful Degradation**: Canvas/pixel-grid worlds (e.g., fantasy consoles) SHOULD expose a parallel semantic tree or text-event log so screen readers and terminal clients receive structured announcements.

## 3. Internationalization: Unicode UAX #9 BiDi & Project Fluent (`I11`)

Combining [Unicode Standard Annex #9 (UAX #9 — Bidirectional Algorithm)](https://unicode.org/reports/tr9/) with [Project Fluent](https://projectfluent.org/):

- **Bidirectional Text Isolation (`UAX #9`)**: User-generated handles, petnames, and chat messages mixing LTR and RTL scripts MUST be wrapped in Unicode Bidirectional Isolate controls (`FSI` `U+2068` / `PDI` `U+2069`, or HTML `dir="auto"` / `<bdi>`) to prevent spoofing and layout corruption.
- **Asymmetric Grammar & Community Overlays (`Project Fluent`)**: Unlike rigid `printf`/`MessageFormat` strings, [Project Fluent](https://projectfluent.org/) allows translators in target languages to express pluralization, grammatical gender, and case selection independently of the source language's structure. Storing `.ftl` bundles as content-addressed Track B blobs lets communities publish signed translation overlays without modifying the underlying world code.

## 4. Streaming Media & Interactive Audio: Opus, WebVTT & MoQ (`I12`)

Mapping Track I §6.3's two media classes onto primary standards:

| Media Class                               | Codec / Framing Standard                                                                                                      | Caption & Metadata Layer                                                                                    | Transport Alignment in `id`                                                                                                                                             |
| ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Recorded / VOD Blobs (`media.manifest/1`) | [Opus (`RFC 6716`)](https://datatracker.ietf.org/doc/html/rfc6716) inside fragmented CMAF/WebM chunks verified via Bao/BLAKE3 | [W3C WebVTT](https://www.w3.org/TR/webvtt1/) time-aligned captions & chapter cues stored as companion blobs | Content-addressed Track B range requests; fully offline-cacheable and seekable                                                                                          |
| Live Interactive Voice (`< 150 ms`)       | [Opus (`RFC 6716`)](https://datatracker.ietf.org/doc/html/rfc6716) 20 ms frames with in-band FEC and DTX                      | Optional real-time WebVTT / transcript event stream                                                         | [IETF Media over QUIC (MoQ)](https://datatracker.ietf.org/wg/moq/about/) publish/subscribe over QUIC streams & datagrams, aligning directly with `id`'s Iroh/QUIC stack |

## 5. Primary Sources (Verified Live 2026-12-11)

- [W3C Web Content Accessibility Guidelines (WCAG) 2.2](https://www.w3.org/TR/WCAG22/)
- [W3C Accessible Rich Internet Applications (WAI-ARIA) 1.2](https://www.w3.org/TR/wai-aria-1.2/)
- [Unicode Standard Annex #9 — Unicode Bidirectional Algorithm](https://unicode.org/reports/tr9/)
- [Project Fluent — Localization System](https://projectfluent.org/)
- [IETF RFC 6716 — Definition of the Opus Audio Codec](https://datatracker.ietf.org/doc/html/rfc6716)
- [W3C WebVTT: The Web Video Text Tracks Format](https://www.w3.org/TR/webvtt1/)
- [IETF Media Over QUIC (MoQ) Working Group](https://datatracker.ietf.org/wg/moq/about/)
