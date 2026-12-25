# HTML Viewer App (`html-viewer`)

Multi-platform Lynx/w3m-style semantic TUI and sanitized HTML viewer.

## Capabilities & Invariants

- **HTML Sanitizer**: Strips `<script>...</script>`, `<style>...</style>`, and inline `on*=` event handlers; neutralizes `javascript:`, `vbscript:`, `data:text/html`, protocol-relative `//`, and backslash `/\` URLs while preserving safe text and numbered links `[1]..[9]`.
- **WASM Embed Containment**: Parses `<embed-slot kind="wasm">` (rendered via `Ui.embed_slot`) together with `<noscript>` fallback text.
- **Semantic Markup Validator**: Rejects `!important` (`CSS_IMPORTANT_FORBIDDEN`), unnamed interactive controls (`UNNAMED_INTERACTIVE_CONTROL`), banned presentation attributes `class=`/`style=` (`BANNED_PRESENTATION_ATTR`), and dangerous URL schemes (`DANGEROUS_URL_SCHEME`), and clamps contrast assertions below `4.5` to `4.5`.
- **Zero-ESC Stdio**: Escape-free plain text output via `Line.format_lines`.

## Commands

- `open <path>` — Open sample or app route (`/sample`, `/clean`, `/xss`, `/embed`, `/apps/docs-viewer`, etc.).
- `follow <1..9>` — Navigate to numbered link `[N]` (`NAVIGATED: <target>`).
- `back` — Pop navigation history.
- `links` — Display numbered link directory.
- `embed` — Load `<embed-slot kind="wasm">` page with `<noscript>` fallback.
- `sanitize <html>` — Sanitize untrusted HTML input directly.
- `validate <css_or_markup>` — Validate semantic markup/CSS and contrast assertions.
- `quit` — End session.
- `challenge` — Start Link Quest (see below).

## Link Quest (Arcade Challenge)

`challenge` (or `play`) starts a 6-round sanitizer quiz about the sample
pages: numbered-link counts and targets on `/sample`, neutralized URLs,
stripped handlers/scripts and the safe link on `/xss`, and the validator's
contrast-clamp floor (×10). You have 3 lives; a wrong answer costs one
(`DANGER` on the last), correct answers score 100–350 points plus a streak
bonus, and `hint` costs 30 points once per round. Answer with `answer <n>`
or a bare number; browsing (`open`/`follow`) stays available mid-quest.
Clearing all 6 rounds wins with a grade (S/A/B/C); running out of lives
loses (F). `next` after finishing starts a harder run with combined-count
questions, `challenge restart` retries level 1, and `challenge off` exits.
Idle behaviour is unchanged when no quest is active.

## Platforms & Manifest

Declared in `app.toml`:

- **App metadata**: `id = "html-viewer"`, `name = "HTML Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web interface**: `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/html-viewer"`
- **Supported platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle**: `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/html-viewer-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["http.fetch"]` (note: current `core/App.roc` returns `wants = |_model| "{}"`, defines 6 inline `expect` tests, and does not yet issue runtime `http.fetch` capability requests)

## Build & Test

```bash
roc test pkgs/id/apps/html-viewer/core/main.roc
bash pkgs/id/apps/html-viewer/program/build.sh
bash pkgs/id/apps/html-viewer/web/build.sh
bash pkgs/id/apps/html-viewer/stdio/build.sh
```
