# Research Supplement: Bidirectional Web Equivalents & Asset-Slot Substitution (Track F §4 & §5)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md` (§4 _Everyday Utilities Audit & Bidirectional "Website Equivalents"_ & §5 _User-Supplied Assets: Tilesets, Sprites & Generalized Blob Substitution_, `IDEA-0450`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `F7` (Progressive-enhanced ID App → Web serving — HTML Living Standard & MDN Progressive Enhancement), `F8` (Content-addressed asset verification — W3C Subresource Integrity), `F9` (Untrusted user-supplied asset confinement — W3C CSP Level 3 & pure handle substitution)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track F §4 proposed bidirectional "Website Equivalents" (ingesting websites into `id` apps and serving `id` apps as progressively enhanced public/private web pages), and §5 defined the platform-enforced Asset Slot contract keeping untrusted user-supplied asset bytes out of pure Roc guests (`IDEA-0450`). This supplement grounds both surfaces in the [WHATWG HTML Living Standard](https://html.spec.whatwg.org/multipage/), [MDN Progressive Enhancement](https://developer.mozilla.org/en-US/docs/Glossary/Progressive_Enhancement), [W3C Subresource Integrity (SRI)](https://www.w3.org/TR/SRI/), and [W3C Content Security Policy (CSP) Level 3](https://www.w3.org/TR/CSP3/).

## 2. Progressive-Enhanced ID App → Web Serving (`F7`)

Following [MDN Progressive Enhancement](https://developer.mozilla.org/en-US/docs/Glossary/Progressive_Enhancement) and semantic elements in the [WHATWG HTML Living Standard](https://html.spec.whatwg.org/multipage/):

1. **Tier 0 — Zero-JS Semantic HTML**: `id-render` lowers `Ui.roc` views directly to semantic HTML (`<main>`, `<nav>`, `<form>`, `<button>`, `<table>`) backed by standard HTTP `GET`/`POST` form actions. Read-only worlds and turn-based utilities work in text browsers, RSS/archivers, and JS-disabled environments without requiring a Wasm runtime.
2. **Tier 1 — Enhanced Live Hydration**: When JavaScript/WebSocket is available, the same semantic DOM upgrades to live `ID-ENV/1` patch diffs without duplicating layout logic or breaking deep links.

## 3. Content-Addressed Asset Verification with SRI (`F8`)

[W3C Subresource Integrity (SRI)](https://www.w3.org/TR/SRI/) allows browsers to verify that fetched external assets match an expected cryptographic digest (`integrity="sha384-..."`) before execution or rendering.

- **Alignment with Track F §5 Asset Slots (`IDEA-0450`)**: Because `id` asset slots bind logical slot names (e.g., `chess.piece.white_king`) to content-addressed Track B blob hashes (`BLAKE3` internally; `SHA-384` SRI digest emitted on HTTP web-gateway projections), user-supplied tilesets, audio packs, and theme overrides are tamper-evident end-to-end even when served through untrusted CDN mirrors.

## 4. Untrusted Asset Confinement via CSP Level 3 & Pure Handles (`F9`)

User-supplied assets (custom sprites, SVG tilesets, fonts, audio) are a classic XSS and data-exfiltration vector on web gateways. Combining Track F §5's pure handle substitution with [W3C Content Security Policy (CSP) Level 3](https://www.w3.org/TR/CSP3/):

| Boundary            | Enforcement Mechanism                                                                                                                                                                                                            | Threat Mitigated                                                                                             |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Roc Guest Boundary  | Guest receives only opaque `AssetHandle` IDs + validated metadata (width/height/duration); raw bytes never enter Roc linear memory                                                                                               | Parser bugs, memory exhaustion, and nondeterministic decoding inside pure world logic                        |
| Browser Web Gateway | Strict `CSP Level 3`: `default-src 'none'; img-src 'self' blob:; media-src 'self' blob:; script-src 'none'` on asset origins, plus `Content-Disposition` / `X-Content-Type-Options: nosniff` and sanitized/rasterized SVG policy | Script execution inside uploaded SVGs, MIME-confusion attacks, and unauthorized third-party tracking beacons |

## 5. Primary Sources (Verified Live 2026-12-11)

- [WHATWG HTML Living Standard](https://html.spec.whatwg.org/multipage/)
- [MDN Web Docs — Progressive Enhancement](https://developer.mozilla.org/en-US/docs/Glossary/Progressive_Enhancement)
- [W3C Subresource Integrity (SRI)](https://www.w3.org/TR/SRI/)
- [W3C Content Security Policy (CSP) Level 3](https://www.w3.org/TR/CSP3/)
