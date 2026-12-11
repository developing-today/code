# Phase 1 Research — Track D: Platforms — Components, Specializations, Capability Expressions, Composition, Pre-Flight, Kitty+Companion & ECS

- **Target Repo Path:** `doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`
- **Programme Reference:** `Refs #18437` (`PROMPT.md` §Phase 1, Track D)
- **Date (UTC):** `2026-12-02`
- **Pinned `developing-today/code` `main` Snapshot:** `0625e277cef41951ba1d3726fc46472178cf781f` (post-PR `#18429` multiplatform suite, post-PR `#18435` `PROMPT.md`, post-PR `#18442` Phase 0 `idea-inventory.toml` with 457 entries)
- **Existing Book Chapters Extended (Not Duplicated):**
  - `pkgs/id/book/design/capabilities-providers.md`, `shells-surfaces.md`, `worlds-runtime.md`, `scale-hardening.md`
  - `pkgs/id/book/research/clients.md`, `research-clients.md`, `roc.md`, `scale.md`, `research-idea-inventory.md`
  - `doc/2026-11-24T02-45-34Z_design_roc-platform-composer/`, `doc/2026-11-24T03-36-48Z_design_id-feature-composition/` (`#14056`), `doc/2026-11-08_design_id5781.md` (`#5781`), `doc/2026-11-08_decision_id5854_per_target_composition.md` (`#5854`), `doc/2026-11-08_decision_id5855_rendering_pipeline_conformance.md` (`#5855`)
- **Epistemic Discipline:** Every repository symbol, line number, external protocol sequence, and benchmark baseline cited below was directly verified via GitHub API, upstream specifications, or RFCs. Unmeasured performance projections, target SLOs, and candidate budgets are explicitly tagged **`[Speculation]`**. Historical papers whose full PDFs were not HTTP-fetched on this VM are tagged **`[Bibliographic reference; full text not fetched on VM]`**.

---

## Executive Summary

ID already possesses an unusually strong platform spine on `main`: a pure Roc guest ABI (`Plaza v1` + standalone `roc-web-wasm` + `roc-stdio` + 5 protocol platforms `roc-{html,gopher,gemini,telnet,ssh}`), a 38-element `semantic/1` presentation surface (`Ui.roc` + `WorldSurface::Semantic` + `id-render`), structural purity & `Embed`/`Integrate` composition algebra (`id-caps`), a machine-readable shell contract (`shell-contract.v1.json` rev 15, `shell-suite.v1.json`), a Kitty graphics stills encoder and Kitty keyboard state machine (`id-worlds`), a Bevy 0.19.1 journal-authoritative ECS bridge (`id-bevy-bridge`, `id-bevy-presenter`), and a detailed Roc Platform Composer architecture (`#14056`).

This Track D report closes the eight structural gaps required to turn that spine into a unified, honest, high-scale, local-first platform engineering discipline:

1. **Component Translatability Catalogue (§1):** Reconciles a verified drift between `id-render/src/vocabulary.rs` (`#5849`, 32 elements including `settings`) and `id-core/src/world_presentation/semantic.rs` (`ALLOWED_SEMANTIC_KINDS`, 38 elements omitting `settings` and adding 7 elements), documents all **39 portable kinds** plus **12 new cross-platform component kinds** (`semantic/2` candidates) across **7 platform classes** with explicit accessibility and graceful-degradation contracts.
2. **Honest Platform Specializations (§2, `IDEA-0447`):** Extends `#5854`'s build-time presentation cascade to **runtime/behavioral specializations** via a signed `app.toml` + canonical CBOR manifest (`id.specialization-manifest.v1`), four behavioral-divergence severity tags (`cosmetic-only`, `ergonomic-enhanced`, `feature-extended`, `rules-divergent`), a 4-transport pre-connect Query API (HTTP, iroh QUIC, CLI, Gemini), and a deterministic client disclosure card.
3. **Capability-Requirement Expression Language (§3, `IDEA-0446`):** Defines a bounded LL(1) grammar, TOML/CBOR AST, and single-pass Rust evaluator supporting `required`, `optional`, `all_of`, `any_of`, `prefer([...])`, and scoped parameter narrowing (`http.fetch`, `fs.scoped`, `time.tick`, `surface.graphics`), paired with a pure Roc runtime probe (`RocCap.is_granted`) for crash-free graceful degradation.
4. **Custom Platform Composition (§4, `#14056`):** Provides end-to-end designs for (a) Terminal + Scoped HTTP (`curl`), (b) Plan 9–inspired + `openat2(2)`/`cap-std` isolated filesystem scopes (`per-user`, `per-world`, `per-world-user`), (c) combined FS + HTTP with exfiltration disclosure escalation, and (d) server-side automatic minimal capability-bundle generation yielding deterministic BLAKE3 bundle hashes and signed receipts.
5. **Client Pre-Flight Negotiation (§5):** Specifies a 4-step connect-time handshake producing either a structured **Explainable Refusal** (mirroring the failed expression subtree + concrete remediation hints) or a hash-bound **Agreed Session Capability Set** integrated with `#12921` capability-change notices.
6. **New Platforms & 120fps Kitty + Companion Platform (§6, `IDEA-0448`):** Maps 5 unlocked front-ends and designs the two-process **Kitty Graphics Terminal + Companion Platform Server** (`id-companion/1`): local POSIX `shm_open` (`t=s`, explicitly handling Kitty's mandatory immediate `shm_unlink`) + `CSI ? 2026 h/l` synchronized output + Kitty keyboard (`CSI > 3 u`) for an `8.33 ms` 120 fps local budget, remote iroh QUIC unreliable datagrams (RFC 9221) for dirty-tile/compressed streaming, a 3-zone trust boundary banning `t=f` arbitrary terminal file reads, and a 5-tier degradation ladder.
7. **ECS Performance Architecture (§7, `IDEA-0457`):** Architects an archetype + sparse-set (`bevy_ecs` `StorageType::{Table, SparseSet}`) parallel deterministic fixed-timestep simulation model supporting 100–2,500+ concurrent users via spatial-hash/quadtree + graph-topology interest management, relevance-tiered replication rates (60/10/1 Hz), and **two-plane decoupling** of microsecond in-RAM ECS ticks from asynchronous group-committed graph checkpoints—solving the verified `5,180 µs` synchronous fsync wall and the 256-participant cap—with a concrete multi-bot benchmark harness and pass/fail SLO plan.
8. **Platform Development Method & Conformance Test Kit (§8):** Codifies conventions across Capability Tiers **Level 0–4** and specifies a 6-suite machine-runnable conformance kit (`id-platform-conformance`) extending `shell-suite.v1.json`, `#5855`, and `#12821`, plus explicit **Heavy-Use + Local-First P2P symmetry (§9)**.

---

## 1. Component Translatability Catalogue

### 1.1 Ground-Truth Audit of ID's Landed Vocabulary (`main` @ `0625e277`)

Direct source inspection reveals **two parallel vocabularies** currently living in `main`, plus an important lowering gap that Phase 2/3 must reconcile:

1. **Compile-time `#5849` Registry (`pkgs/id/crates/id-render/src/vocabulary.rs:39-349`):** Defines **32 semantic elements** (`document`, `page`, `section`, `nav`, `heading`, `card`, `list`, `item`, `table`, `row`, `cell`, `image`, `link`, `master-detail`, `detail`, `text`, `strong`, `emphasis`, `form`, `field`, `alert`, `button`, `dialog`, `menu`, `menu-item`, `toolbar`, `sidebar`, `tabs`, `tab`, `settings`, `preference`, `note`), plus two compile-time-only directives: `conditional` (`#5854 §5`, embellishment only) and `raw` (`kind = html | css`, authored source only). Universal slots: `assert` (`#5850`) and `show` (`#5849 §8`). Forbidden presentation attributes: `class`, `style`, `width`, `color`, `align` (`vocabulary.rs:365`).
2. **Runtime `semantic/1` Wire Vocabulary (`pkgs/id/crates/id-core/src/world_presentation/semantic.rs:24-63` & `pkgs/id/examples/roc-world/Ui.roc:1-1455`):** Defines **`ALLOWED_SEMANTIC_KINDS`** with **38 elements**: 31 of the 32 `#5849` elements (**omitting `settings`**!) plus 7 runtime elements (`code`, `pre`, `divider`, `panel`, `split`, `status-bar`, `embed-slot`). Hard DoS bounds: `MAX_SEMANTIC_BYTES = 256 KiB`, `MAX_SEMANTIC_DEPTH = 64`, `MAX_SEMANTIC_NODES = 4096`, `MAX_SEMANTIC_ACTIONS = 64` (`semantic.rs:14-20`). Every `WorldSurface` variant must provide a deterministic, control-char-free `text_projection()` (`semantic.rs:198`).
3. **Verified Lowering Gap in `id-render/src/lower_semantic.rs:261-569`:** While `lower_semantic_html`, `lower_semantic_terminal`, `lower_semantic_gopher`, and `lower_semantic_gemini` handle core document/form/table/embed elements explicitly, **10 `#5849` interactive/chrome elements** (`dialog`, `menu`, `menu-item`, `toolbar`, `sidebar`, `tabs`, `tab`, `master-detail`, `detail`, `preference`) currently fall through to the `_ => <section data-kind="...">` wildcard in `lower_semantic_html` (lines 554–566) and generic `== title ==` blocks in terminal/Gopher/Gemini (lines 749–763, 883–901). Meanwhile, the compile-time lowerers (`lower.rs`, `lower_native.rs`, `lower_gui.rs`) target `#5849`'s 32-element IR separately.

**Reconciliation Decision (Unifying into `semantic/1.1` → `semantic/2`):** Add `settings` to `ALLOWED_SEMANTIC_KINDS` and `Ui.roc`, add `code`, `pre`, `divider`, `panel`, `split`, `status-bar`, `embed-slot` to `id-render/src/vocabulary.rs` as data rows (honoring `#5855` Invariant 6: _"tables are data"_), and implement dedicated lowering arms for all 10 currently fallthrough elements across all 4 lowerers. That gives **39 canonical portable base elements** before adding the 12 new `semantic/2` kinds below.

### 1.2 Target Platform Classes (7 Canonical Columns)

Every component in Parts A and B is specified across the 7 shipped/target ID client classes:

| Code       | Platform / Wire Class                                    | Landed Crate / Example on `main`                                                     | Key Constraints                                                                                                                                                                                                           |
| ---------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **WEB**    | Zero-WASM Native HTML5/DOM (`roc-html`)                  | `id-platform-html`, `id-render::lower_semantic_html`, `/native/{app}`                | Semantic HTML5 + ARIA + CSS; form POST / SSE updates; `<noscript>` safe; zero JS required except `<embed-slot kind="wasm">`.                                                                                              |
| **WASM**   | Browser WASM (`roc-web-wasm`)                            | `examples/roc-web-wasm/` (`renderer.mjs`, `embed.mjs`, `<roc-wasm-app>`)             | Client-side DOM + Canvas2D/WebGL2 + Shadow DOM + `WasmSessionPool`; local 60–120 fps presentation, isolated `CapBridge`.                                                                                                  |
| **TUI**    | Kitty / Truecolor ANSI TUI (`roc-world`, `id-tui-shell`) | `id-tui-shell`, `id-render::lower_semantic_terminal(ansi=true)`, `kitty_graphics.rs` | Cell grid (`Screen`), ANSI SGR, box drawing, mouse/Kitty keyboard (`CSI > flags u`), Kitty graphics (`a=T`/`a=f`/`t=s` / `t=d`) when gated.                                                                               |
| **STDIO**  | Plain Line / Stdio (`roc-stdio`, `DisplayMode::Text`)    | `examples/roc-stdio/`, `Line.roc`, `lower_semantic_terminal(ansi=false)`             | Strict zero `0x1B` ESC bytes; line-oriented stdin/stdout; deterministic numbered prompts `[1]..[N]`; ideal for scripts, screen readers, bots, `ssh line:<app>`.                                                           |
| **GEMINI** | Gemini Protocol (`roc-gemini`)                           | `id-platform-gemini`, `lower_semantic_gemini`                                        | TLS-only `text/gemini` (`#`/`##`/`###`, `* `, `> `, triple-backtick preformat, `=> url label`); no inline links, no multi-field forms (uses `10`/`11` single-prompt queries); optional client TLS certs (Gemini spec).    |
| **GOPHER** | Gopher Protocol (`roc-gopher`, RFC 1436)                 | `id-platform-gopher`, `lower_semantic_gopher`                                        | Stateless menu lines (`i` info, `0` text, `1` dir, `7` search/input, `h` HTML `URL:`, `I`/`g` image) terminated by `.\r\n`; no styling, no multi-field forms (RFC 1436).                                                  |
| **TTY**    | Telnet / SSH Stream (`roc-telnet`, `roc-ssh`)            | `id-worlds/src/{world_telnet.rs,world_ssh.rs}`                                       | `roc-ssh` supports `ID_DISPLAY` (`alternate`, `primary`, or `text`) (TUI or STDIO); `roc-telnet` negotiates RFC 854/857/858/1073/1091 (`ECHO`, `SGA`, `NAWS`, `TTYPE`) in ANSI or NVT line mode (loopback/overlay gated). |

### 1.3 Part A — Landed Base Vocabulary Catalogue (All 39 Portable Kinds)

Grouped by functional family while explicitly accounting for **every single one of the 39 elements** (`38` in `semantic.rs` + `settings` from `vocabulary.rs`):

| Element Kind(s)                                                                                                                                                     | Semantics & ARIA Role                                                                                                         | WEB (HTML5)                                                                                                                 | WASM (Browser)                                                        | TUI (Kitty/ANSI)                                                                                                     | STDIO (Plain Line)                                                               | GEMINI (`text/gemini`)                                                                                                                                        | GOPHER (RFC 1436)                                                                              | TTY (Telnet/SSH)                                                | Explicit Graceful Degradation Rule                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`document`, `page`**                                                                                                                                              | Root version envelope (`document`) & routable screen (`main`).                                                                | `<!doctype html><main>` + `<title>`                                                                                         | Root Shadow DOM `<main>` container                                    | Alternate screen + header rule + title bar                                                                           | Title line + `---` underline                                                     | `# <title>` header                                                                                                                                            | `i<title>\tfake\t(NULL)\t0`                                                                    | SSH `alternate`: TUI; SSH `text`/NVT: STDIO                     | Strips chrome; title emitted as first plain line.                                                                                                                                                                                                |
| **`section`, `card`, `panel`**                                                                                                                                      | Thematic labelled region (`region`/`group`).                                                                                  | `<section>` / `<article class="id-card">` / `id-panel` + `<h2>`/`<h3>`                                                      | Boxed DOM region with focus scope                                     | Unicode box `┌─ title ─┐` / bordered pane                                                                            | `+- title -+` / `== title ==`                                                    | `## <title>` + body paragraphs                                                                                                                                | `i=== <title> ===` info banner                                                                 | ANSI box if `NAWS`>=40 else ASCII `+-`                          | Border/box collapses to heading + indented body.                                                                                                                                                                                                 |
| **`split`, `sidebar`, `master-detail`, `detail`**                                                                                                                   | Multi-pane spatial layout (`region`/`complementary`).                                                                         | CSS Flexbox/Grid `.id-split`, `<aside>`, 2-col master/detail                                                                | Reactive `id-layout` split panes                                      | Ratatui/pane vertical/horizontal splits (responsive SM page split)                                                   | Sequential sections with `[Pane 1/N]` headers                                    | Sequential `##` sections + `=>` links to switch detail view                                                                                                   | Directory (`1`) per pane/item; detail on sub-selector                                          | Narrow `<60` cols collapses splits into numbered views `1..N`   | Spatial layout ALWAYS degrades to ordered linear sections or linked sub-pages without dropping child actions.                                                                                                                                    |
| **`nav`, `toolbar`, `menu`, `menu-item`**                                                                                                                           | Navigation & command collections (`navigation`, `toolbar`, `menu`, `menuitem`).                                               | `<nav>`, `<div role="toolbar">`, `<menu>` / `<button role="menuitem">`                                                      | Interactive menu/toolbar with roving `tabindex` & shortcut hints      | Top/bottom hotkey bar (`[1]..[9]`, `[F10]` menu)                                                                     | Numbered command list `[1] label`                                                | `=> /action/<act> <label>` link group                                                                                                                         | `1<label>\t/action/<act>` menu entries                                                         | Keypress hotkeys in raw mode; numbered choice in line mode      | Popover/dropdown menus degrade to flat inline link/action lists; keyboard shortcuts remain discoverable in labels.                                                                                                                               |
| **`tabs`, `tab`**                                                                                                                                                   | Mutually exclusive view switcher (`tablist`, `tab`, `tabpanel`).                                                              | `<div role="tablist">` + GET/POST tab links (zero-JS URL `?tab=k`) + active `<section>`                                     | Instant local tab switch preserving background state                  | Top/bottom tab strip `[1:Home*][2:Chat]`                                                                             | `Tabs: *1:Home / 2:Chat` + active tab content + `tab <n>` command                | `=> ?tab=<id> [Tab] <title>` links + active tab body                                                                                                          | `1[Tab] <title>\t/app?tab=<id>` + active tab info lines                                        | Same as TUI (raw) or STDIO (line)                               | Client-side instant switching degrades to server-routed tab links (`?tab=k`) while preserving session state on host.                                                                                                                             |
| **`heading` (`level=1..6`)**                                                                                                                                        | Hierarchical document outline (`heading`, `aria-level`).                                                                      | `<h1>`..`<h6>` (clamped `1..6`)                                                                                             | `<h1>`..`<h6>`                                                        | Bold/colored SGR + indent (`\x1b[1m`)                                                                                | `# `..`###### ` ASCII prefix                                                     | `#`, `##`, `###` (levels 4–6 clamped to `###` per Gemtext spec)                                                                                               | `i=== <text> ===`                                                                              | SGR bold if ANSI else `# ` prefix                               | Levels >3 clamp cleanly in Gemtext; visual weight falls back to Markdown-style `#` markers.                                                                                                                                                      |
| **`text`, `strong`, `emphasis`, `note`, `divider`**                                                                                                                 | Prose paragraph (`paragraph`), inline emphasis (`strong`/`emphasis`), side annotation (`note`), thematic break (`separator`). | `<p>`, `<strong>`, `<em>`, `<aside role="note">`, `<hr>`                                                                    | Same semantic HTML inside Shadow DOM                                  | Wrapped prose, SGR bold (`1m`)/italic (`3m`), dim `Note:`, `───`                                                     | Plain wrapped lines, `**bold**`/`_em_`, `Note: ...`, `---`                       | Plain lines; `note` → `> quote`; `divider` → `---` (inline strong/em flattened cleanly)                                                                       | `i` info lines wrapped at 70 cols; `i---`                                                      | SGR if ANSI else STDIO markers                                  | Inline formatting drops to plain UTF-8 without losing word boundaries; never emits raw ANSI in `STDIO`/Gemini/Gopher.                                                                                                                            |
| **`code`, `pre`**                                                                                                                                                   | Monospace inline code & preformatted block (`code`).                                                                          | `<code>`, `<pre><code>`                                                                                                     | Monospace DOM + copy action                                           | Dim/reverse monospace block preserving whitespace                                                                    | Indented / fenced preformat block                                                | Gemtext preformat toggle block (triple-backtick)                                                                                                              | `0` text-file link (if long) or `i` preformatted lines                                         | Exact whitespace, horizontal scroll if > `NAWS`                 | Syntax highlighting is strictly cosmetic; raw characters preserved verbatim (control chars stripped).                                                                                                                                            |
| **`list` (`unordered` / `ordered` / `description`), `item`**                                                                                                        | Homogeneous or keyed collection (`list`, `listitem`).                                                                         | `<ul>`, `<ol>`, `<dl>` + `<li>`/`<dt><dd>`                                                                                  | Virtualized DOM list for >200 items                                   | `* ` / `1. ` / `key: val` with focus cursor                                                                          | `* ` / `1. ` / `key: val` plain lines                                            | `* ` bullet lines (ordered prefixed `* 1. ` since Gemtext has only `*`)                                                                                       | `i* <item>` (or `1` if item is actionable link)                                                | Same as TUI/STDIO                                               | Ordered/description semantics encoded in text prefix when protocol supports only unordered bullets.                                                                                                                                              |
| **`table`, `row`, `cell` (`header` / `data`)**                                                                                                                      | Tabular dataset (`table`, `row`, `columnheader`/`cell`).                                                                      | `<table><caption>` + `<th>`/`<td>`                                                                                          | Sortable/scrollable semantic `<table>`                                | Aligned box-drawn columns; horizontal scroll or card reflow if narrow                                                | Vertical-bar-delimited ASCII rows (`h1`, `h2`)                                   | Preformatted Gemtext aligned ASCII table (or `key: val` list if >60 cols)                                                                                     | Preformatted `i` aligned rows (<=70 cols) or per-row `1` drill-down                            | Box-drawn if ANSI & wide else pipe rows                         | Wide tables degrade to stacked `Header: Value` record cards on narrow displays (`<60` cols) and screen readers.                                                                                                                                  |
| **`image` (`src`, `alt`, `bind`)**                                                                                                                                  | Content image (`img`, mandatory `alt` per `#5849`).                                                                           | `<img src alt loading="lazy">`                                                                                              | `<img>` or Canvas blit                                                | Kitty Graphics (`a=T`, `f=100` / `f=32` via `GraphicsGate`) → Halfblock `▀` truecolor → ASCII art → `[Image: <alt>]` | `[Image: <alt>] (<src>)`                                                         | `=> <src> [Image] <alt>` (Gemini has no inline images)                                                                                                        | `I<alt>\t<src>` (or `g` for GIF) Gopher binary item                                            | Kitty/Sixel/Halfblock if terminal probed, else `[Image: <alt>]` | Never omits `alt`; missing/refused decode falls back cleanly down the `#6012` cost ladder to `[Image: <alt>]` (per `research-clients.md:45`).                                                                                                    |
| **`link` (`to`, `disabled-when`)**                                                                                                                                  | Navigation trigger (`link`).                                                                                                  | `<a href>` (validated safe schemes only)                                                                                    | `<a href>` or host navigation event                                   | Blue underlined `[N] label (target)` selectable by number/cursor                                                     | `[N] label (target)` (enter `N` to follow)                                       | `=> <to> <label>` (standalone Gemtext line; inline links hoisted to end of paragraph with `[N]` footnotes!)                                                   | `1`/`0`/`h` (`URL:` for http/https) menu line                                                  | Same as TUI/STDIO                                               | Inline links hoist to numbered footnotes on line-oriented protocols (Gemini/Gopher) so zero navigation targets vanish.                                                                                                                           |
| **`form`, `field` (`text`, `password`, `number`, `checkbox`, `choice`, `date`, `file`), `button`, `settings`, `preference` (`toggle`, `choice`, `text`, `number`)** | Data submission & configuration (`form`, per-kind input roles, `button`).                                                     | `<form method="post">`, `<label><input>` / `<select>`, `<button type="submit">`                                             | Controlled reactive inputs + client-side validation + host submit     | Interactive focusable form widgets (`id-tui-shell/src/form.rs`), masked `*` for `password`                           | Sequential prompt wizard (`Field label [default]: `) or `set <k> <v>` / `submit` | Single-field → `=> /input` returning `10` (normal) / `11` (sensitive `password`). Multi-field → stateful multi-step prompt links (`Step 1/N`) + `=> /submit`! | `7<label>\t/input` single query; multi-field → stateful menu of `7` field setters + `1 Submit` | Raw mode: TUI form; line mode: sequential prompts               | Multi-field forms NEVER fail on single-input protocols (Gemini `10`/`11`, Gopher `7`): lowerer synthesizes per-field setter routes + final submit link backed by host draft state. `file` fields refuse cleanly if `client.file.read` is absent. |
| **`alert` (`error`, `warning`, `info`, `success`), `dialog` (`title`, `show`)**                                                                                     | Status live region (`alert`) & modal confirmation (`dialog`).                                                                 | `<div role="alert">`, `<dialog open>` (or zero-JS inline confirmation form)                                                 | ARIA live region + focus-trapped `<dialog>`                           | Colored banner (`[ERROR]`) / centered modal overlay trapping keys until confirmed                                    | `[ALERT:<kind>] <msg>` / `[CONFIRM: <title>] (y/n)` prompt                       | `> [!KIND] <msg>` / dedicated confirmation screen with `=> /confirm` & `=> /cancel`                                                                           | `i[KIND] <msg>` / confirmation submenu with `1 Confirm` & `1 Cancel`                           | Same as TUI/STDIO                                               | Modals degrade to dedicated confirmation views/prompts so destructive actions retain explicit two-step confirmation even without overlays.                                                                                                       |
| **`status-bar`**                                                                                                                                                    | Persistent session/mode footer (`status`).                                                                                    | `<footer role="status">`                                                                                                    | Bottom status strip                                                   | Fixed bottom terminal row (inverse video)                                                                            | Single trailing `[Status: ...]` line                                             | Final `> Status: ...` line                                                                                                                                    | Final `iStatus: ...` line                                                                      | Bottom row in `alternate`, trailing line in `primary`/`text`    | Non-essential status updates coalesce; never interrupts active text entry.                                                                                                                                                                       |
| **`embed-slot` (`kind=wasm` / `app`, `app`, `slot`, `mode=embed` / `integrate`, `fallback`)**                                                                       | Isolated or integrated child app container (`region`).                                                                        | `kind=wasm` → `<roc-wasm-app>` + mandatory `<noscript>` fallback; `kind=app` → server-rendered SSR `<section>` / `<iframe>` | `WasmSessionPool` isolated Shadow DOM instance + separate `CapBridge` | `id-tui-shell/src/world_mux.rs` live `WorldHub` child pane in split rect                                             | `[Embed: <app>] <fallback>` + command `focus <slot>` to switch stdin/stdout      | `=> /apps/<app> [Open embedded app: <app>] <fallback>`                                                                                                        | `1[App] <fallback>\t/apps/<app>`                                                               | Multiplexed pane in raw SSH/TUI; linked sub-app in line mode    | Strictly preserves `CompositionMode::Embed` isolation (`id-caps/src/composition_purity.rs`); protocols without inline embedding render a first-class link to open the child app standalone plus `fallback` summary.                              |

### 1.4 Part B — 12 Proposed New Cross-Platform Component Kinds (`semantic/2` Candidates)

Researching ID's 42 multiplatform apps (`PROJECT.md`), starter conformance games (`IDEA-0452`), knowledge tools (`obsidian`, `notion`, `jira`, `core-graph`), media viewers, and Track F/I needs identifies **12 high-leverage component kinds** that translate cleanly across multiple platforms while degrading deterministically everywhere. Each carries a mandatory semantic fallback contract (consistent with `#5849`, `#5855`, `#6010`, and `research-clients.md`).

| #   | New Kind (`semantic/2`)          | Core Semantics, Required Attrs & ARIA Role                                                                                                                                                                                                 | Native / High-Fidelity Platforms       | WEB (Zero-WASM)                                                                                | WASM                                                                                 | TUI (Kitty/ANSI)                                                                               | STDIO                                                                            | GEMINI                                                                                | GOPHER                                                               | TTY (Telnet/SSH)                             | Explicit Graceful Degradation Contract                                                                                                                                                                                        |
| --- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | -------------------------------------------------------------------- | -------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | **`canvas` / `pixel-grid`**      | 2D raster/sprite framebuffer (`width`, `height`, `pixel_blob_hash` or `palette`+`cells`, `alt`, optional `semantic_overlay[]`; role `img` + linked `region` for overlay actions).                                                          | WASM, TUI (Kitty), Native/Bevy         | `<img src="/blob/{h}.png" alt>` + `<map>` or HTML action list                                  | HTML `<canvas>` / WebGL2 blit at 60–120 fps + accessible overlay DOM                 | Kitty `a=T`/`a=f` (`f=32` / `f=100`) → Halfblock `▀` 24-bit → ASCII shade ramp                 | `[Canvas WxH: <alt>]` + semantic overlay entity list                             | `=> /blob/{h}.png [View <alt>]` + overlay action links                                | `I<alt>\t/blob/{h}.png` + overlay menu items                         | Kitty if probed → Halfblock → ASCII → text   | Rule-bearing state MUST live in `semantic_overlay[]` (never pixels alone, per `clients.md:61`). Missing/refused pixel decode degrades cleanly to overlay list + `alt`.                                                        |
| 2   | **`selection-grid` / `board`**   | 2D addressable game/data board (`cols`, `rows`, `cells[{x,y,tag,glyph,label,selected,actions}]`, `cursor`; role `grid` / `gridcell`, per `#6010` semantic cell tags).                                                                      | WEB, WASM, TUI, Native, Mobile         | `<table>` of `<button>`/`<a>` cells (`POST /move?x=&y=`) + legend                              | Interactive Canvas/DOM board with sprites + arrow/click cursor                       | Sprite tiles via Kitty `a=p` OR colorized glyph grid (`hjkl`/arrows + legend)                  | Coordinate ASCII board (`a1..h8`) + `move <coord> <action>` prompt               | Preformatted Gemtext ASCII board + `=> /cell/<x>/<y>` or `10` move prompt             | Preformatted `i` board + `7 Move (e.g. e2e4)` search selector        | Raw TUI board or line-mode coordinates       | Sprite/color enhancements are strictly optional (`#6010`); glyph + coordinate + action name guarantees identical legal moves on every client from 4K Bevy to Gopher.                                                          |
| 3   | **`tree` / `outline`**           | Collapsible hierarchical nodes (`nodes[{id,label,depth,expanded,has_children,action}]`; role `tree` / `treeitem`, `aria-expanded`).                                                                                                        | WEB, WASM, TUI, Native, Mobile         | Nested `<details><summary>` (zero-JS native expand/collapse!) + links                          | Virtualized keyboard-navigable ARIA `tree` with drag-drop alternative                | Indented `▾`/`▸` box-tree (`←`/`→` collapse/expand, `↑`/`↓` move)                              | Indented `[+]`/`[-]` numbered outline (`expand <n>`, `open <n>`)                 | Flattened indented links `=> ?toggle=<id> [+] <label>`                                | Nested Gopher directories (`1` per folder/subtree)                   | TUI tree (raw) or STDIO outline (line)       | Drag-and-drop reparenting MUST always have an explicit `Move under <id>` action (`research-clients.md:55`); nested hierarchies degrade to drill-down pages on Gopher/Gemini.                                                  |
| 4   | **`timeline` / `stream`**        | Reverse/forward chronological event feed with cursor pagination (`direction`, `live`, `cursor`, `entries[{id,ts,author,kind,summary,body,actions}]`; role `feed` / `article`).                                                             | WEB, WASM, TUI, STDIO, Gemini, Gopher  | `<section role="feed">` + `<article>` list + optional SSE live append + `?after=<cursor>` link | Smooth virtualized live stream via WebSocket + unread jump badge                     | Scrollable reverse/forward log pane with live append & pause-on-scroll                         | Streaming stdout lines `[ts] author: text` (append-only, tail-friendly!)         | Chronological `### ts — author` entries + `=> ?after=<cursor> Older`                  | Info lines + `1 Older entries` / `1 Refresh`                         | Live TUI pane (raw) or tailing lines (line)  | Live push degrades cleanly to explicit pull/refresh + opaque cursor pagination (`?after=`); ordering invariant preserved everywhere.                                                                                          |
| 5   | **`diff`**                       | Structured old-vs-new comparison (`mode=unified` / `split`, `left_label`, `right_label`, `hunks[{old_start,new_start,lines[{op,text}]}]` (`op` in `ctx` / `add` / `del`); role `region` + accessible line prefixes).                       | WEB, WASM, TUI, STDIO, Gemini          | Semantic `<table class="id-diff">` with `<ins>`/`<del>` and `+/-` markers                      | Side-by-side or unified virtual diff with fold toggles                               | Side-by-side (wide `>=100` cols) or unified ANSI green/red with `+`/`-` prefixes               | Standard unified diff (`@@ ... @@`, `+`, `-`, ` `)                               | Preformatted Gemtext `diff` block (unified diff)                                      | `0` plain-text unified diff file or `i` unified lines                | Side-by-side ANSI or unified plain           | Color NEVER carries sole add/delete meaning; `+`/`-`/` ` textual sigils are mandatory on every target.                                                                                                                        |
| 6   | **`progress` / `meter`**         | Bounded progress or scalar gauge (`kind=progress` / `meter`, `label`, `value?`, `min`, `max`, `low?`, `high?`, `unit?`; role `progressbar` / `meter`).                                                                                     | WEB, WASM, TUI, Native, Hardware       | Native `<progress>` / `<meter>` + visible numeric text `42 / 100 (42%)`                        | Animated bar/gauge + ARIA value updates                                              | Unicode block bar `[████░░░░] 42%`                                                             | `Label: 42/100 (42%)` (or `Label: working...` if indeterminate)                  | `Label: [####----] 42% (42/100)`                                                      | `iLabel: [####----] 42%`                                             | TUI block bar or ASCII `[####----]`          | Indeterminate progress emits explicit status text without spinner ANSI spam in STDIO/screen readers.                                                                                                                          |
| 7   | **`command-palette`**            | Searchable command/world/action launcher (`placeholder`, `query`, `commands[{id,label,category,shortcut?,action}]`; role `combobox` + `listbox`).                                                                                          | WASM, TUI, Native, WEB                 | `<form role="search"><input name="q">` + filtered `<ul>` of `<button>` actions                 | Modal `Ctrl+K` fuzzy-filter combobox                                                 | Floating `Ctrl+K` fuzzy filter modal in TUI                                                    | `cmd <filter>` interactive search + numbered matches                             | `=> /cmd` (`10` query prompt) returning filtered `=>` action links                    | `7 Command search\t/cmd` returning matching `1` menu items           | Modal in raw TUI; `cmd <q>` in line mode     | Instant client-side fuzzy matching degrades to server-filtered query (`GET /cmd?q=...`, Gemini `10`, Gopher `7`) exposing the exact same command set.                                                                         |
| 8   | **`viewport-2d` / `map`**        | Pannable/zoomable 2D coordinate space for graphs, whiteboards, tilemaps (`bounds`, `camera{x,y,zoom}`, `objects[{id,x,y,w,h,kind,label,actions}]`, `edges[]`; role `application` + mandatory accessible `list` index).                     | WASM, Native/Bevy, TUI (Kitty), WEB    | Server-rendered SVG (`<svg>` with `<a>` nodes) + accessible entity table                       | Pan/zoom Canvas/WebGL2 + DOM focusable object index                                  | Kitty rendered map/graph (D5 polar/grid) + right-hand selectable entity list                   | Structured object index (`id @ (x,y) [links: ...]`) + `pan`/`zoom`/`select <id>` | `=> /map.svg` / ASCII minimap + full `=> /obj/<id>` entity index                      | ASCII minimap `i` lines + `1 <label> (x,y)` per object               | Kitty/Braille/ASCII map + object index       | Viewport zoom/pan is local presentation state (`research-clients.md:53`); non-spatial platforms operate directly on the canonical object+edge index with zero loss of actions.                                                |
| 9   | **`audio-cue` / `media-player`** | Semantic sound cue (`cue_id`, `description`, `decorative`, optional `blob_hash`, `media_type`, `duration_ms`, `captions_vtt_hash`; role `region` + live announcement when non-decorative).                                                 | WEB, WASM, Native, Mobile, Voice Shell | `<audio controls>` / `<video controls>` + `<track kind="captions">` + visible transcript       | WebAudio / HTML5 media + synchronized WebVTT captions                                | OSC/companion audio bridge when granted + visible `[♪ <description>]` / timed caption line     | `[Audio: <description>]` + optional transcript dump                              | `=> /blob/{h} [Audio/Video: <description> (mm:ss)]` + `=> /captions/{h}`              | `s`/`9` binary media item + `0` transcript text item                 | Same as TUI/STDIO                            | Mirrors Blorb §9 (`research-clients.md:24`): consequential cues MUST carry authored `description` + captions; muted/denied audio NEVER hides rule-changing information.                                                       |
| 10  | **`toast` / `badge`**            | Non-modal transient feedback (`toast`: `severity`, `message`, `ttl_ms`, `action?`; role `status`) & compact metadata pill (`badge`: `label`, `tone`; role `status` / inline text).                                                         | WEB, WASM, TUI, Native, Mobile         | Non-blocking banner `<div role="status">` / `<span class="id-badge">`                          | Stacked auto-dismiss toast region (pauses on focus/hover) + pill                     | Transient bottom-right toast overlay (above status bar) / `[badge]`                            | `[Notice] <message>` / `[badge]` inline                                          | `> Notice: <message>` / `[badge]`                                                     | `iNotice: <message>` / `[badge]`                                     | Overlay in raw TUI; line notice in line mode | Auto-dismiss is presentation-only; any toast carrying an `action` degrades to a persistent inline link/action until acknowledged or superseded.                                                                               |
| 11  | **`rich-editor`**                | Structured/plain/code/markdown multi-line text buffer with explicit commit boundary (`doc_id`, `syntax` in `plain`, `markdown`, `code`, `roc`, `content`, `revision`, `readonly`, `save_action`; role `textbox`, `aria-multiline="true"`). | WEB, WASM, Native, TUI                 | `<form><textarea name="content">` + submit `<button>` (zero-JS safe!)                          | ProseMirror / CodeMirror / textarea with IME pre-edit isolation + CRDT/revision sync | Multi-line TUI buffer (line numbers, Ctrl+S submit) or `$EDITOR` handoff when client-permitted | Heredoc / line-edit protocol (`edit <line> <text>`, `.` EOF to commit)           | Single-line `10` append / edit-line selector + link to web/CLI editor for full buffer | `7 Append line` + explicit handoff notice for large multi-line edits | Raw TUI editor or line-edit commands         | IME pre-edit & cursor live locally (`research-clients.md:37`); `revision` enables optimistic concurrency detection; constrained protocols degrade to line-append/replace or explicit handoff without corrupting the document. |
| 12  | **`sparkline` / `chart`**        | Compact data visualization (`chart_kind` in `sparkline`, `bar`, `line`, `scatter`, `title`, `series[{name,points[(x,y)]}]`, `unit`; role `img` + mandatory sibling accessible `table`).                                                    | WEB, WASM, TUI, Native                 | Inline `<svg>` chart + `<details>` collapsible data `<table>`                                  | Interactive Canvas/SVG chart with hover tooltips + ARIA table                        | Unicode sparkline (`▁▂▃▄▅▆▇█`) / Braille plot (`⣿`) / Kitty PNG                                | Summary stats (`min/med/max/last`) + compact data rows                           | Preformatted Gemtext ASCII bar/sparkline + min/max/latest table                       | `i` ASCII bars + `0` CSV/table data item                             | Unicode sparkline (UTF-8) or ASCII `#` bars  | Every chart MUST serialize its raw `series` points (never pre-rasterized pixels only), guaranteeing exact numerical inspection on plain text, screen readers, and data tools.                                                 |

---

## 2. Honest Platform Specializations, Clearly Declared (`IDEA-0447`)

### 2.1 Extending `#5854` From Presentation Overrides to Behavioral Honesty

Decision `#5854` (`doc/2026-11-08_decision_id5854_per_target_composition.md`) established a strict 5-layer build-time cascade for _styling and layout_:

$$\text{Platform defaults} < \text{Theme tokens} < \text{Semantic assertions} < \text{Per-target override map} < \text{Raw CSS (web only)}$$

and mandated that build-time `conditional` blocks carry **non-essential embellishment only** (`#5854 §5`).

However, real-world ID apps and worlds legitimately need **platform specializations beyond cosmetics**:

- A web-first publishing world that serves custom raw HTML/CSS, HTTP `Cache-Control`/`ETag`/`Content-Type` headers, HTTP cookies, or Server-Sent Events (`text/event-stream`) streaming.
- A terminal-native power tool that uses Kitty keyboard release events (`CSI > 3 u`), Kitty graphics (`t=s`/`a=f`), mouse-drag capture, or custom terminal keybindings.
- A Gemini-native capsule that authenticates users via Gemini's native TLS client-certificate TOFU idiom (status `60`/`61`/`62` in the Gemini Protocol Specification).
- A desktop/local companion app that accesses an isolated per-world local folder (`fs.scoped`) for offline asset packs or scratch builds.

The danger is **silent divergence**: a user connecting over terminal or Gemini assumes they are playing the same game or using the same world as a browser user, while web users quietly get extra commands, extra data, or different rules. ID's invariant (`PROMPT.md` §Track D) is:

> **Honesty Invariant:** Every non-universal platform specialization MUST be declared in machine-readable, signed metadata queryable _before_ connecting, tagged with its exact behavioral-divergence severity, and enforced by the host runtime (undeclared specializations are blocked or flagged by conformance/runtime gates).

### 2.2 Four Behavioral-Divergence Severity Tags

Every declared specialization carries exactly one monotonically ordered `divergence` severity tag:

| Severity Tag             | Ordinal | Meaning                                                                                                                                                                                                               | Concrete Examples                                                                                                                                                                                      | Mandatory Client Pre-Connect UX                                                                                                                                                                                                                         |
| ------------------------ | ------: | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`cosmetic-only`**      |     `0` | Visual, typographic, or styling differences only. Identical inputs, identical reachable actions, identical authoritative world state transitions across all supported platforms.                                      | Raw CSS on web (`#5854`), custom theme packs, Kitty 120fps sprite tiles replacing ANSI glyphs (`#6010`), Bevy 3D camera smoothing.                                                                     | Silent or compact green badge (`Portable behavior · visual styling on web/kitty`). Never blocks connect.                                                                                                                                                |
| **`ergonomic-enhanced`** |     `1` | Richer input cadence or navigation ergonomics that still map 1:1 onto the exact same authoritative actions available on all portable platforms.                                                                       | Kitty key-release events (`CSI > 3 u`), mouse drag-and-drop alongside `Move under...`, keyboard chord macros, browser SSE instant push vs manual refresh.                                              | Informational badge (`Portable rules · enhanced controls on kitty/web`). No extra confirmation needed.                                                                                                                                                  |
| **`feature-extended`**   |     `2` | Adds platform-local convenience features or auxiliary surfaces that do not alter shared world rules or competitive fairness for other participants.                                                                   | Optional `fs.scoped` local caching/export, Gemini client-cert auto-identity binding, HTTP RSS/Atom/JSON webhook export, clipboard copy/paste shortcuts.                                                | Explicit pre-connect notice listing which extra features are active on _your_ platform vs _other_ platforms; single-click proceed.                                                                                                                      |
| **`rules-divergent`**    |     `3` | Reachable actions, visible information, or execution behavior **meaningfully differ** depending on which platform connects (including raw HTTP endpoints with custom auth/cookies or platform-only gameplay actions). | Web-only HTML/JS custom canvas tool with no semantic equivalent; raw HTTP cookie/header endpoint changing server response logic; terminal-only raw PTY execution; asymmetric platform-exclusive roles. | **Mandatory blocking pre-connect interstitial** (no default "Proceed" button, mirroring `#12921`) stating verbatim: _"Users on different platforms do NOT run identical behavior in this world"_ with side-by-side platform diff before `join` is sent. |

### 2.3 Specialization Declaration Format (`app.toml` + Signed Graph Record)

Extending `pkgs/id/crates/id-cli/src/app_manifest.rs` (`AppManifest`, which already uses `#[serde(deny_unknown_fields)]`), we add an optional `[specializations]` section to `app.toml` AND a canonical CBOR signed graph artifact (`id.specialization-manifest.v1`, domain-separated per `IDEA-0016` receipt discipline):

```toml
# Inside pkgs/id/apps/<app>/app.toml
[specializations]
schema_version = 1
portable_core = "semantic/1"           # Base contract shared by all supported platforms
default_equivalence = "identical-rules" # "identical-rules" | "platform-divergent"

[[specializations.entries]]
id = "web-custom-css"
platform = "roc-html"                  # Target platform ID (or target class: "web", "terminal", "gemini", "native")
kind = "raw-css"                       # Closed enum: raw-html | raw-css | raw-http-headers | http-cookies | http-sse-stream | kitty-graphics | kitty-keyboard | terminal-keybindings | gemini-client-cert | local-fs-access | native-engine-hook
divergence = "cosmetic-only"           # cosmetic-only | ergonomic-enhanced | feature-extended | rules-divergent
summary = "Applies custom typography and dark/light CSS variables on web."
affects_other_platforms = false
other_platform_behavior = "Other platforms render identical semantic/1 structure with platform default styling."
requires_capabilities = []             # Optional linkage to Capability-Requirement Expression (§3)

[[specializations.entries]]
id = "http-webhook-headers"
platform = "roc-html"
kind = "raw-http-headers"
divergence = "feature-extended"
summary = "Exposes ETag caching and text/event-stream live push over HTTP."
affects_other_platforms = false
other_platform_behavior = "Terminal uses /id-world/1 push frames; Gemini and Gopher use pull navigation."
params = { response_headers = ["ETag", "Cache-Control"], streaming = "sse", cookies = false }
requires_capabilities = []

[[specializations.entries]]
id = "gemini-cert-identity"
platform = "roc-gemini"
kind = "gemini-client-cert"
divergence = "feature-extended"
summary = "Maps a Gemini TLS client certificate fingerprint (TOFU) to a session alias."
affects_other_platforms = false
other_platform_behavior = "Web and terminal authenticate with standard ID Ed25519 session keys."
params = { status_on_missing = 60, cert_binding = "session-alias-only" }

[[specializations.entries]]
id = "local-export-folder"
platform = "roc-world"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "Saves exported transcripts into a dedicated per-world-user folder."
affects_other_platforms = false
other_platform_behavior = "Web/Gemini/Gopher clients view transcripts inline without local file writes."
requires_capabilities = ["fs.scoped"]
```

**Signed Graph Record (`id.specialization-manifest.v1`):** When a world release is published or installed into the graph, the compiler/host packs `[specializations]` together with `program_module_hash` and the compiled capability-requirement AST (§3) into canonical CBOR (`id-core` canonical CBOR), hashes it with BLAKE3 (`manifest_digest`), and signs it with the publisher/world authority key. Any host running a specialization _not_ declared in the active release's `manifest_digest` (e.g., emitting `Set-Cookie`, injecting `<style>` raw CSS, requesting Gemini status `60`, or issuing Kitty APC sequences when undeclared) is blocked by the host shim and fails the Conformance Kit (§8).

### 2.4 Pre-Connect Query API (4 Transports)

Every transport exposes the **exact same canonical `WorldPreflightManifest`** before any `join` or session mutation occurs (zero side effects, strictly read-only, cacheable by `manifest_digest`):

1. **HTTP / Web (`roc-html`, `id-web`):**
   - `GET /.well-known/id/world/{world_id}/preflight` (or `OPTIONS /native/{app}` with `Accept: application/vnd.id.preflight+json; version=1`)
   - Returns `200 OK` with `Content-Type: application/vnd.id.preflight+json; version=1`, `ETag: "<manifest_digest>"`, containing `{ world_id, release_hash, manifest_digest, signature, purity_level, portable_core, supported_platforms, highest_divergence, specializations: [...], requirements: <CapExprAST>, server_ceiling: {...} }`.
2. **Iroh QUIC & WebSocket (`/id-world/1`, extending `shell-contract.v1.json` rev 15 `query` phase):**
   - New query-phase client frame `{"type": "preflight_query", "world_id": "...", "client_platform": "kitty-tui", "contract_rev": 16}` (sent in `query` phase, **prior** to `join`!).
   - Server responds with `{"type": "preflight_manifest", ...}` carrying the exact signed `WorldPreflightManifest` CBOR/JSON payload.
3. **CLI (`id-cli`):**
   - `id world preflight <id://... | ticket | https://...> [--platform <id>] [--json]`
   - Fetches via iroh/HTTP without joining, runs the local solver (§5), and prints the human-readable divergence & capability report.
4. **Gemini (`roc-gemini`):**
   - `gemini://<host>/<world>/.id-preflight` (also linked at the top of any world landing page that has `highest_divergence >= feature-extended` via `=> /.id-preflight [Platform behavior & capabilities]`).
   - Returns `20 text/gemini` rendering the exact deterministic pre-connect summary card, plus `=> /.id-preflight.json` (`20 application/json`) for Gemini-capable smart clients.

### 2.5 Client UX Contract ("Does This World Act Differently on My Platform?")

Every ID shell (Web, WASM, TUI, CLI, Native/Bevy, Gemini) renders a deterministic **Pre-Connect Parity Card** answering the user's exact question directly:

```text
┌─ Pre-Connect Inspection: "weather-journal" (release blake3:9f2a…c1) ──────────┐
│ Parity verdict: FEATURE-EXTENDED (same core rules; extra platform features)   │
│                                                                               │
│ Your platform (roc-world / Kitty TUI):                                        │
│   + [feature-extended] Saves exports to isolated per-world-user folder        │
│   + [cosmetic-only]    Kitty graphics thumbnails for weather maps             │
│                                                                               │
│ Differences on OTHER platforms in this world:                                 │
│   • roc-html (Web):    [cosmetic-only] custom CSS; [feature-extended] SSE     │
│   • roc-gemini:        [feature-extended] TLS client-cert alias               │
│   • roc-gopher/stdio:  Portable semantic/1 core only                          │
│                                                                               │
│ Core rules identical for all participants? YES (0 rules-divergent entries)    │
│ Capabilities:                                                                 │
│   [REQUIRED] http.fetch (allow: api.weather.gov:443, GET, <=64 KiB)  -> OK    │
│   [OPTIONAL] fs.scoped (per-world-user, rw, <=10 MiB)                -> OK    │
│                                                                               │
│   [ Connect (agree hash: 4d81…e0) ]   [ Connect without fs.scoped ]  [Abort]  │
└───────────────────────────────────────────────────────────────────────────────┘
```

If any entry carries `divergence = "rules-divergent"`, the header turns to `RULES-DIVERGENT — Platforms in this world do NOT share identical behavior`, highlights the exact rules divergence first, and withholds any default-focused accept button (mirroring `#12921`'s no-default-button rule).

---

## 3. Capability-Requirement Expression Language (`IDEA-0446`)

Today `app.toml` only expresses flat lists (`capabilities.request = [...]`, `platforms.permissions = [...]` in `app_manifest.rs:144,229`). Flat lists cannot express _"requires `http.fetch`, optionally uses `fs.scoped` and skips caching if absent"_, nor _"needs either `surface.kitty_shm` OR `surface.kitty_direct` OR `surface.halfblock`, strictly in that preference order"_.

### 3.1 Formal EBNF Grammar

The Capability-Requirement Expression Language (`id-cap-expr/1`) is an unambiguous, bounded, pure boolean/preference constraint language (zero Turing-completeness, zero recursion, bounded AST depth `<= 16`, bounded AST nodes `<= 256` to prevent pre-flight DoS):

```ebnf
Document      ::= "schema_version" "=" "1"
                  [ "required" "=" Expr ]
                  [ "optional" "=" "[" [ OptClause { "," OptClause } ] "]" ] ;

OptClause     ::= "{" "id" "=" Ident "," "expr" "=" Expr
                      [ "," "degrade_note" "=" String ] "}" ;

Expr          ::= AllOf | AnyOf | Prefer | CapAtom ;

AllOf         ::= "all_of" "(" "[" [ Expr { "," Expr } ] "]" ")" ;
AnyOf         ::= "any_of" "(" "[" Expr { "," Expr } "]" ")" ;
Prefer        ::= "prefer" "(" "[" Expr { "," Expr } "]" ")" ;

CapAtom       ::= CapName [ "(" ParamList ")" ] ;
CapName       ::= Ident { "." Ident } ;               (* e.g. http.fetch, fs.scoped *)

ParamList     ::= Param { "," Param } ;
Param         ::= Ident "=" Value ;
Value         ::= String | Integer | Boolean | StringList ;
StringList    ::= "[" [ String { "," String } ] "]" ;

Ident         ::= [a-z] { [a-z0-9_-] } ;
Integer       ::= [0-9]+ ;
Boolean       ::= "true" | "false" ;
```

**Operator Semantics:**

- **`all_of([e1, ..., ek])`:** Satisfied iff _every_ child expression `ei` is satisfied; resulting grant set is the parameter-merged union of all children (failing closed if two branches demand incompatible constraints on the same capability). Empty `all_of([])` is trivially satisfied (pure app).
- **`any_of([e1, ..., ek])`:** Satisfied iff _at least one_ child `ei` is satisfied. Unlike `prefer`, branches are unordered; the solver selects the branch with the **lowest disclosure risk** (minimal `cap_class` weight, breaking ties by canonical AST order) so the user grants the least privilege necessary!
- **`prefer([e1, ..., ek])`:** Strict left-to-right ordered choice. Evaluates `e1`, then `e2`, ..., `ek`, committing to the **first** satisfiable branch and pruning all lower-priority branches from the active capability bundle! (Crucial for rendering/transport ladders like `prefer([surface.kitty_shm, surface.kitty_direct, surface.ansi_halfblock, surface.text])`.)
- **`optional = [{ id, expr, degrade_note }, ...]`:** Evaluated independently _after_ `required` succeeds. Each optional clause resolves to either `Granted(id, minimal_grants)` or `Absent(id, shortfall_reason)`. An unsatisfied optional clause **never** fails pre-flight, and its `id` is passed to the app's runtime bootstrap probe (§3.4).

### 3.2 TOML Surface Syntax (`app.toml`) & Canonical CBOR/JSON AST

Authors write human-readable TOML inside `app.toml` (compiled by `id-caps` into canonical CBOR for hashing & pre-flight wire transfer):

```toml
[capabilities.requirements]
schema_version = 1

# World REQUIRES outbound HTTP GET to api.weather.gov:443 AND at least one presentation tier
# (strictly preferring Kitty SHM -> Kitty direct -> ANSI -> plain text).
[capabilities.requirements.required]
op = "all_of"
items = [
  { cap = "http.fetch", params = { allow = ["api.weather.gov:443"], methods = ["GET"], max_bytes = 65536, max_redirects = 2, timeout_ms = 5000 } },
  { op = "prefer", items = [
      { cap = "surface.graphics", params = { tier = "kitty-shm", max_fps = 120 } },
      { cap = "surface.graphics", params = { tier = "kitty-direct" } },
      { cap = "surface.screen",   params = { ansi = true } },
      { cap = "surface.semantic", params = { version = 1 } },
  ] },
]

# World OPTIONALLY uses a per-world-user folder for caching weather forecasts; skips cleanly if absent.
[[capabilities.requirements.optional]]
id = "forecast-cache"
degrade_note = "Without local file storage, forecasts are fetched live each session instead of cached."
[capabilities.requirements.optional.expr]
cap = "fs.scoped"
params = { scope = "per-world-user", mode = "rw", max_bytes = 10485760, max_files = 256 }
```

### 3.3 Scoped Parameter Narrowing Rules (Zero-Widening Invariant)

Aligned with `id-config`'s `CeilingWidened` rule (`capabilities-providers.md:75`) and `id-caps/src/http_fetch_url.rs:55-84` (`http_fetch_entry_admits`), parameter satisfaction `satisfies(requested, offered_ceiling)` obeys strict partial-order narrowing:

| Capability             | Scoped Parameters                                                                                                                                        | Satisfaction Predicate (`requested <= ceiling`)                                                                                                                                                                                                                                                                                             |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`http.fetch`**       | `allow: [host[:port]]`, `path_prefixes?: [str]`, `methods`: list of `GET`, `HEAD`, `POST`, ..., `max_bytes: u64`, `max_redirects: u8`, `timeout_ms: u32` | Every requested `host[:port]` is explicitly admitted by `ceiling.allow` via exact `normalize_http_fetch_host` + port match (zero wildcards, zero userinfo, per `http_fetch_url.rs:58-65`); `req.methods ⊆ ceil.methods`; `req.max_bytes <= ceil.max_bytes`; `req.max_redirects <= ceil.max_redirects`; `req.timeout_ms <= ceil.timeout_ms`. |
| **`fs.scoped`**        | `scope`: `per-world-user`, `per-world`, or `per-user`, `mode`: `ro` or `rw`, `max_bytes: u64`, `max_files: u32`                                          | Scope lattice `per-world-user ≼ per-world ≼ per-user` (narrower scope allowed under broader ceiling ONLY if explicitly permitted; default requires exact scope match to avoid accidental cross-world placement); `ro ≼ rw`; `req.max_bytes <= ceil.max_bytes`; `req.max_files <= ceil.max_files`.                                           |
| **`time.tick`**        | `min_interval_ms: u32`, `max_timers: u8`                                                                                                                 | `req.min_interval_ms >= ceil.min_interval_ms` (cannot tick faster than ceiling allows!); `req.max_timers <= ceil.max_timers`.                                                                                                                                                                                                               |
| **`kv.*` / `blob.*`**  | `max_bytes: u64`, `max_keys: u32`, `max_item_bytes: u64`                                                                                                 | Every numeric bound `<=` ceiling bound.                                                                                                                                                                                                                                                                                                     |
| **`surface.graphics`** | `tier`: `kitty-shm`, `kitty-direct`, `web-canvas`, or `native-gpu`, `max_fps: u16`                                                                       | Client advertises exact supported tier bitset AND `req.max_fps <= client.max_fps`.                                                                                                                                                                                                                                                          |
| **Unknown cap/param**  | Any unregistered cap name or unrecognized parameter key                                                                                                  | **Fail closed** (`EvalError::UnknownCapability` / `UnknownParameter`), mapped to `CLASS_UNKNOWN` (`cap_class.rs:16`).                                                                                                                                                                                                                       |

### 3.4 Deterministic Rust Evaluator Semantics

```rust
pub enum CapExpr {
    Atom { cap: String, params: BTreeMap<String, ParamVal> },
    AllOf(Vec<CapExpr>),
    AnyOf(Vec<CapExpr>),
    Prefer(Vec<CapExpr>),
}

pub struct EvalContext<'a> {
    pub registry: &'a ProviderRegistry,
    pub host_ceiling: &'a CapabilityCeiling,     // Operator / server ceiling
    pub client_offers: &'a ClientCapOfferSet,    // Client platform capabilities
    pub user_policy: &'a UserCapPolicy,          // Remembered grants / denials (#12921 / #14050)
}

pub enum EvalOutcome {
    Satisfied {
        /// Minimal exact grants needed (only winning branches of AnyOf/Prefer + satisfied optionals).
        granted: BTreeMap<String, NarrowedCapGrant>,
        /// Optional clause IDs that succeeded -> true, or cleanly degraded -> false (with reason).
        optional_status: BTreeMap<String, OptionalResolution>,
        /// Deterministic BLAKE3(canonical_cbor(granted, optional_status, release_hash)).
        agreement_hash: [u8; 32],
    },
    Unsatisfied {
        /// Structured proof tree naming every failing required branch & exact parameter mismatch.
        shortfall: ShortfallNode,
    },
}
```

**Complexity & Determinism:** Bounded single-pass evaluation over a DAG/tree of `<= 256` nodes completes in `< 50 µs` `[Speculation — microbenchmark target in §8]` with zero allocations proportional to untrusted network traffic, deterministic tie-breaking by canonical cap-class risk weight then lexicographic order, and identical output on both client and server given the same `(WorldPreflightManifest, ClientCapOfferSet, UserCapPolicy, HostCeiling)`.

### 3.5 Graceful Degradation Contract & Runtime Probe ABI

To fulfill the graceful-degradation rule (_"world requires `http.fetch`, optionally uses `fs.scoped`, and skips caching cleanly when absent"_), the host injects a **deterministic `cap_state` bootstrap event** under participant `0` (preserving Plaza v1's pure `update(model, 0, event)` architecture in `roc.md:13-24`) immediately after `init(seed)` and before any participant input:

```json
{
  "kind": "cap_state",
  "version": 1,
  "agreement_hash": "4d81a2...",
  "granted": {
    "http.fetch": { "allow": ["api.weather.gov:443"], "methods": ["GET"], "max_bytes": 65536 },
    "surface.screen": { "ansi": true }
  },
  "optional": {
    "forecast-cache": { "granted": false, "reason": "user_declined" }
  }
}
```

In pure Roc (`RocCap.roc`), apps inspect `RocCap.optional_granted(model.caps, "forecast-cache")`:

- **When `Bool.True`:** `wants` emits a `fs.scoped.read("cache.json")` request before calling `http.fetch`, and writes back via `fs.scoped.write("cache.json", body)`.
- **When `Bool.False`:** `wants` **never emits** `fs.scoped.*` requests at all—skipping the cache layer cleanly with zero `cap_denied` error noise, zero retry storms, and full replay determinism (since the `cap_state` bootstrap event is recorded in the session journal!).
- **Defense-in-depth:** If a buggy app still emits `fs.scoped.read` when absent, the host rejects it with `cap_denied` (never panicking or widening), and the Conformance Kit (§8) flags the app for emitting ungranted wants.

---

## 4. Capability Composition into Custom Platforms (`#14056`)

This section builds directly on the landed **Roc Platform Composer** design (`doc/2026-11-24T02-45-34Z_design_roc-platform-composer/2026-11-24T02-45-34Z_design_roc-platform-composer.md` and `doc/2026-11-24T03-36-48Z_design_id-feature-composition/2026-11-24T03-36-48Z_design_id-feature-composition.md`, §8, `#14056`):

- **Three-level narrowing (`composer §3.3`):** (1) **Composition** (platform construction time — omission gate: unselected capabilities do not exist in generated `pf.*` modules or bespoke-compiled host binaries); (2) **Declaration** (app build time — checked against the platform's embedded canonical manifest); (3) **Grant** (install/run time — operator/user scopes, allowlists, quotas).
- **Content-addressed identity (`composer §3.2`, `feature-comp §8.2`):** `bundle_hash = BLAKE3(canonical_cbor(schema_v, target_class, sorted(cap@version), composition_params, catalogue_v, host_impl_versions, roc_nightly_pin))`.
- **Two host compilation shapes (`feature-comp §8.4`):** Universal host + generated interface/config for rapid on-demand compositions (seconds), graduating to **bespoke-compiled profiles** (unselected host code physically absent) for production profiles.

Below are concrete, end-to-end architectures for all four required Track D custom platform compositions.

### 4.1 Example 1: Terminal + Scoped HTTP (`curl`) Platform

**Goal:** Identical to the standard terminal platform (`roc-world` / Plaza v1: `Screen`, `Key`, `Term`, `Ui`, `Line`, `RocJson`, `RocGrid`, `RocCap`, `RocText`), **except** Roc apps may issue outbound HTTP requests strictly to a declared allowlist of hosts/ports/paths/methods.

1. **Composition Manifest (`id-term-http-scoped@1`):**
   - `target_class = "terminal-wasm32"` (or `"terminal-x64musl"`)
   - `caps = ["id.term.screen@1", "id.term.input@1", "id.http.fetch@1"]`
   - `composable["terminal-wasm32"] = yes` (verified: no raw TCP sockets, no ambient DNS exfiltration, no TLS cert override).
2. **Generated Roc Interface (`pf/HttpFetch.roc`):**
   - Exposes _only_ pure request builder helpers (for Plaza `wants` mediation) OR, in direct-effect composed Roc profiles, `get! : { url : Str, headers : List (Str, Str) } => Result HttpResponse [DisallowedHost, DisallowedMethod, DisallowedPath, BodyTooLarge, Timeout, NetworkErr Str]`. No raw `Tcp`, `Udp`, `Env`, or `File` modules are generated—unselected effects are literally unnameable.
3. **Host Enforcement Pipeline (Zero-Escape HTTP Shim):**
   - **Step 1 (Parse & Validate):** Calls `id_caps::http_fetch_url::validate_http_fetch_url(url)` (`http_fetch_url.rs:34-53`) — rejects non-`http`/`https`, rejects credentials (`user:pass@`), caps URL length (`MAX_HTTP_FETCH_URL_BYTES`).
   - **Step 2 (Exact Allowlist Match):** Calls `http_fetch_entry_admits(entry, url)` (`http_fetch_url.rs:67-84`) — exact normalized hostname + exact port (no wildcard `*.example.com`, no implicit alternate ports), PLUS checks `method ∈ granted.methods` and normalized `path.starts_with(prefix)` if `path_prefixes` is constrained.
   - **Step 3 (DNS Pinning + SSRF Guard):** Resolves DNS inside the host shim, rejects private/reserved IPs (`127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16` cloud metadata, `::1`, `fc00::/7`, `fe80::/10`) _unless_ the operator's local-dev ceiling explicitly opts into `allow_loopback = true`, and connects directly to the validated socket IP with SNI/Host pinned (defeating DNS rebinding!).
   - **Step 4 (Per-Hop Redirect Re-Validation):** Redirects (`301`/`302`/`303`/`307`/`308`) are **never** followed blindly by the HTTP client; each hop re-runs Steps 1–3 against the allowlist up to `max_redirects` (default `0` or `<= 2`).
   - **Step 5 (Bounded Streaming & Audit):** Reads at most `granted.max_bytes` within `timeout_ms`, enforces per-world rate/byte quota (`#1067`), and appends a structured audit record (`#1063`, URL digest, status, bytes, latency—never response secrets).

### 4.2 Example 2: Isolated File-Access Platform Scopes (Plan 9 + `openat2` / `cap-std`)

**Architectural Lineage:** Directly adopts **Plan 9's per-process private namespaces** (Pike et al., 1995, _"Plan 9 from Bell Labs"_, Computing Systems 8(3) `[Bibliographic reference; full text not fetched on VM]`): a process does not receive a global filesystem tree and ask permission for paths; instead, the host constructs a **private root view** where only the permitted subtree exists, so paths outside the scope are unnameable. On Linux/POSIX hosts without requiring `CAP_SYS_ADMIN` mount namespaces, ID implements this via:

- Pre-opened directory file descriptors (`dirfd`) held exclusively by the host capability shim.
- Kernel-enforced **`openat2(2)`** (`<linux/openat2.h>`, verified directly on VM) with **`RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`** — atomically defeating `..` traversal, symlink swaps (TOCTOU), `/proc/self/fd` magic links, and bind-mount escapes!
- Cross-platform Rust enforcement via Bytecode Alliance's **`cap-std::fs::Dir`** (verified from `bytecodealliance/cap-std/README.md`), which uses `openat2` on Linux and capability-safe component-wise traversal on macOS/Windows to prevent CWE-22 path traversal.

**Three Strictly Isolated Storage Scopes:**

| Scope Mode                                                                       | Host Backing Root Layout                                       | Visibility & Sharing Boundary                                                                                                                                                                          | Concurrency & Quota Enforcement                                                                                                                                            | `cap_class` Disclosure                                                                                           |
| -------------------------------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **(a) `per-world-user`** _(Strictest default — recommended for almost all apps)_ | `<data_root>/fs/wu/<blake3(concat(world_id, 0x00, user_pk))>/` | Strictly private to ONE `(world, user)` pair. Neither other users in the same world nor other worlds of the same user can see or open a single byte.                                                   | Single-user atomic temp-file + `renameat2`/link inside `dirfd`; per-pair byte (`max_bytes`) & file-count (`max_files`) ledger checked pre-write.                           | `fs.scoped.world_user` (low risk; maps to app's own private folder)                                              |
| **(b) `per-world`**                                                              | `<data_root>/fs/w/<blake3(world_id)>/`                         | Shared across authorized participants of ONE world (e.g., world map cache, collaborative scratch assets). Zero visibility into other worlds or user home directories.                                  | Per-world `RwLock` / advisory lock + atomic replace; writes attributed to actor `user_pk` in audit log; per-world total quota prevents one participant starving the world. | `fs.scoped.world` (medium risk; disclosed as _"shared storage for this world"_)                                  |
| **(c) `per-user`**                                                               | `<data_root>/fs/u/<blake3(user_pk)>/`                          | Shared across all worlds to which this user explicitly grants `per-user` scope (e.g., user's cross-world sprite pack or personal notes vault). Zero visibility into other users or host OS filesystem. | Per-user byte/inode quota; optional read-only (`mode = "ro"`) attenuation strongly encouraged when worlds only read user assets (Track F tilesets).                        | `fs.scoped.user` (elevated risk; explicitly discloses cross-world user data access; excluded from `*` wildcard!) |

**Hard Path & Symlink Rules (All 3 Scopes):**

1. Guest passes only **logical relative paths** (`"saves/slot1.json"`): leading `/`, `\`, NUL, control chars, `.`, `..`, Windows drive letters, and >255-byte segments are rejected syntactically _before_ touching the OS.
2. `symlink` / `hardlink` / `mknod` / `fifo` creation syscalls are **not exposed** in `pf.FsScoped`.
3. Every open executes inside the scope's pre-opened `cap_std::fs::Dir` (`openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`).
4. **App Storage Abstraction Rule (aligning with Track B):** Apps declare logical needs (`fs.scoped(scope="per-world-user", max_bytes=...)`), **never** physical OS paths (`/home/alice/...`). Operators decide where `<data_root>` lives (local NVMe, encrypted volume, or S3-backed virtual FUSE/object cache). Any rare app demanding a specific host directory must declare a `local-fs-access` specialization (§2.3) + `client.file.read` / host-path grant visible pre-connect.

### 4.3 Example 3: Combined File + HTTP Composition (Non-Escalation & Exfiltration Honesty)

Consider a research/weather-journal world composing **both** `fs.scoped(scope = "per-world-user", mode = "rw", max_bytes = 10 MiB)` and `http.fetch(allow = ["api.weather.gov:443"], methods = ["GET"])`.

1. **Zero Ambient Leakage Between Shims:**
   - The `id-composer` generates two disjoint modules (`pf.FsScoped`, `pf.HttpFetch`) backed by two independent host handle structs (`ScopedFsHandle` holding only its `cap_std::fs::Dir` + quota ledger; `ScopedHttpHandle` holding only its allowlist + HTTP client). Neither handle can reach the other's resources or the host OS environment.
   - `pf.HttpFetch` **cannot** accept `file://` URLs (`validate_http_fetch_url` rejects all schemes except `http`/`https`).
   - `pf.FsScoped` **cannot** create symlinks pointing outside its `dirfd` or invoke external processes.
2. **Compound-Risk Exfiltration Disclosure Rule (Extending `id-caps/src/cap_diff.rs`):**
   - Individually, `fs.scoped(per-user, ro)` is an `AmbientRead` and `http.fetch(POST)` is an `ExternalIo`. **Together, they form a data-exfiltration channel** (reading private cross-world files and posting them to an external server).
   - Therefore, the composition evaluator applies a **compound disclosure rule** over the merged `CapabilityProfile` (`id-caps/src/composition_purity.rs`):
     - `fs.scoped(per-world-user)` + `http.fetch(GET only, fixed allowlist)` → **Standard disclosure** (no cross-world user data exposed; outbound data limited to query params to named host).
     - `fs.scoped(per-user)` + `http.fetch(any)` → **Compound Escalation Warning (`compound.exfiltration.user_fs_plus_http`)** prominently displayed in the Pre-Flight UX: _"This world can read your cross-world personal folder AND make outbound HTTP requests to `<hosts>`."_
   - Under `CompositionMode::Embed` (`A ▷ B`), if a pure Layout meta-app embeds this combined-cap world, `A` remains certified **Pure** while `B` runs in its own isolated `CapLedger` and receives the compound disclosure independently. Under `CompositionMode::Integrate` (`A ⋈ B`), `composition_purity::evaluate` upserts both sides into one unified profile, triggering the compound disclosure for the combined app.

### 4.4 Example 4: Server-Side Automatic Minimal Capability-Bundle Generation

When a world is deployed on a hosted server OR started locally (`id serve`), the server must **never** hand the app a kitchen-sink platform containing ambient capabilities the world did not ask for. Instead, `crates/id-composer` (`#14056`) synthesizes the **exact minimal capability bundle** automatically from the evaluated requirement expression:

```text
WorldRelease (app.toml + CapExpr AST)
        │
        ▼
[1. Static Used-Cap Intersection]  (id-caps/src/used_caps.rs, IDEA-0001)
   Verify declared/required caps ⊇ statically discovered used caps; warn/prune unused optional branches.
        │
        ▼
[2. Constraint Solver]  (§3.4 EvalContext: WorldRequirements ∩ HostCeiling ∩ TargetCapabilities)
   Prune unselected AnyOf/Prefer branches and unsatisfied Optional clauses -> MinimalCapSet M
        │
        ▼
[3. Catalogue Closure & Composability Gate]  (#14056 §8.3)
   Resolve transitive `requires`, reject `conflicts`, assert `composable[target] == yes` for every c ∈ M.
        │
        ▼
[4. Canonical Bundle Hash]  (#14056 §8.2)
   bundle_hash = BLAKE3(canonical_cbor(schema_v, target, sorted(M), params(M), catalogue_v, impl_versions, roc_pin))
        │
        ▼
[5. Content-Addressed Cache Lookup / Synthesis]
   - Cache hit  (bundle_hash in registry): attach existing signed platform bundle + host config in <1 ms.
   - Cache miss (arbitrary): generate exact `pf.*` Roc interfaces + narrowed universal-host config (seconds),
     bind host shim dispatcher ONLY to cap IDs in M (all other dispatch slots compile/bind to `CapDenied`).
   - Profile graduation: bespoke Rust/Zig host compile omitting unselected cap code completely (minutes).
        │
        ▼
[6. Auditable Receipt]
   Emit signed `CapabilityBundleReceipt` (`id.bundle-receipt.v1`):
   { world_id, release_hash, bundle_hash, minimal_caps: M, pruned_branches, roc_pin, host_signature }
```

**Security Property (Provable Least Privilege):** Even if a guest Wasm module is later compromised by a logic bug, the host dispatcher for that world instance contains **zero wired provider closures** outside `M`, and for graduated bespoke profiles the unselected provider code is not even linked into the host binary. Both client and operator can recompute `bundle_hash` independently from the signed receipt to verify zero hidden ambient capabilities.

---

## 5. Client Pre-Flight Negotiation

### 5.1 End-to-End 4-Step Handshake Protocol

Pre-flight negotiation runs in the `query` phase of `/id-world/1` (or over HTTP `/.well-known/id/world/{id}/preflight` / Gemini `/.id-preflight`) **strictly before** `join` allocates a world session or runs any guest code on the user's behalf:

```mermaid
sequenceDiagram
    participant U as User / Client Policy
    participant C as ID Client Shell
    participant S as World Host Server

    C->>S: 1. PreflightQuery { world_id, client_platform, client_caps_advertised, contract_rev }
    S-->>C: 2. WorldPreflightManifest { release_hash, purity_level, specializations[], requirements_ast, server_ceiling, sig }
    Note over C: Verify manifest signature & release_hash<br/>Run deterministic LocalSolver(requirements_ast, specializations, client_caps, user_policy, server_ceiling)
    alt Required clause unsatisfied OR rules-divergent refused
        C-->>U: 3a. Explainable Refusal (Structured Shortfall Tree + Remediation Hints)
        Note over C,S: Connection never enters `joined` phase (0 side effects)
    else Satisfied (possibly with degraded optionals)
        C->>U: 3b. Pre-Connect Parity & Cap Notice (#12921 delta vs BaselineStore)
        U-->>C: User approves / narrows optional caps
        C->>S: 4. JoinWithAgreement { world_id, release_hash, selected_grants, optional_grants, agreement_hash }
        Note over S: Server independently re-evaluates & verifies<br/>agreement_hash == BLAKE3(canonical_cbor(agreed_set))
        S-->>C: JoinOk { session_id, confirmed_agreement_hash, active_bundle_receipt }
    end
```

### 5.2 Explainable Refusal Format (Structured Shortfall Tree)

When pre-flight fails, the client NEVER displays a vague _"Cannot connect"_ error. The solver emits a machine- and human-readable `PreflightRefusal` mirroring the exact expression subtree that failed:

```json
{
  "status": "refused",
  "world_id": "world:chess-3d-companion",
  "release_hash": "blake3:a1b2...f0",
  "client_platform": "roc-gemini",
  "shortfalls": [
    {
      "kind": "all_of_failed",
      "children": [
        {
          "kind": "prefer_none_matched",
          "attempted": [
            { "cap": "surface.graphics", "requested": { "tier": "kitty-shm", "max_fps": 120 }, "reason": "client_unsupported", "client_has": "surface.semantic(v1)" },
            { "cap": "surface.graphics", "requested": { "tier": "kitty-direct" }, "reason": "client_unsupported", "client_has": "surface.semantic(v1)" }
          ],
          "remediation": "Connect with a Kitty graphics terminal (id-tui-shell + companion), browser WASM, or Bevy native client."
        },
        {
          "kind": "cap_param_mismatch",
          "cap": "http.fetch",
          "param": "allow",
          "requested": ["api.stockfish.example:443"],
          "ceiling": [],
          "reason": "host_ceiling_denied",
          "remediation": "Ask the world operator to allowlist api.stockfish.example:443 or run a local instance with --allow-http api.stockfish.example:443."
        }
      ]
    }
  ],
  "unsupported_specializations": [
    {
      "id": "live-3d-board-controls",
      "divergence": "rules-divergent",
      "reason": "Requires continuous pointer/gamepad input not available on Gemini."
    }
  ]
}
```

### 5.3 Agreed Session Capability Set & `#12921` Change-Notice Integration

When pre-flight succeeds, both client and server hold an identical **`SessionCapabilityAgreement`**:

- **Fields:** `world_id`, `release_hash`, `agreement_hash = BLAKE3(canonical_cbor(...))`, `active_required_grants`, `active_optional_grants`, `absent_optionals`, `active_specializations`, `server_bundle_hash`, `agreed_at_seq`.
- **Mutual Live Inspection:**
  - Client can inspect at any moment via CLI (`id world session caps`), Web Grant Drawer (`#14050`), or TUI shortcut (`F9` Session Caps).
  - Server exposes a read-only `caps_inspect` frame in `joined` phase returning the server's active `SessionCapabilityAgreement` + per-capability invocation counters so a client can verify the server did not silently drift.
- **Integration with `#12921` (`id-caps/src/cap_diff.rs` + `cap_notice.rs`):**
  - On first connect, `SessionCapabilityAgreement` is stored in the client's `BaselineStore` keyed by `(user_pk, world_id, release_hash)`.
  - On reconnect or mid-session world upgrade (`world_upgrade` frame), the client recomputes the disclosure `message_set` (including specialization divergence escalations and compound FS+HTTP warnings!) and runs `cap_diff::compare(baseline, new)`.
  - **Narrowing** (`new ≼ baseline`, e.g., world drops `fs.scoped`) auto-narrows silently with audit bookkeeping.
  - **Expansion or sideways change** (new cap, wider `http.fetch` host, or specialization escalating from `feature-extended` to `rules-divergent`) **freezes the session before any new capability executes** and presents `#12921`'s delta-only `CapNotice` (`Accept`, `Accept without optional X`, `Pin old release / Disconnect`—no default button).

---

## 6. New Platforms Unlocked & the 120fps Kitty Graphics Terminal + Companion Process (`IDEA-0448`)

### 6.1 Five High-Leverage Platform Front-Ends Unlocked by the Expanded Component Catalogue

Adding the 12 `semantic/2` kinds (§1.4) alongside honest specialization declarations (§2) and pre-flight negotiation (§5) unlocks five major platform front-ends without fragmenting ID's app ecosystem:

| #   | Platform Front-End                                                      | Linked Issues / Crates                                                                     | Primary Component Kinds Exercised                                                                           | Key Value Unlocked                                                                                                                                                                                                      |
| --- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | **High-FPS Kitty Graphics Terminal + Companion (`id-kitty-companion`)** | `#1071`, `IDEA-0028`, `IDEA-0448`, `id-worlds/src/kitty_graphics.rs`, `world_ssh/kitty.rs` | `canvas`/`pixel-grid`, `viewport-2d`, `selection-grid`, `split`, `command-palette`, `embed-slot`            | 120 fps GPU-rendered Bevy/2D/3D worlds inside a terminal over local SHM or remote iroh QUIC—without granting the terminal arbitrary local DLL/FS authority (§6.2).                                                      |
| 2   | **Native Desktop / Bevy GUI (`id-native-shell` + `id-bevy-presenter`)** | `#15022`, `#1072`, `#5781`, `IDEA-0039`, `id-bevy-bridge`                                  | All 39+12 kinds, native OS menus/dialogs (`#5852`), custom GUI overrides (`#5853`), `audio-cue`             | Bidirectional embedding: ID embeds Bevy game worlds AND external Bevy games embed ID's social/chat/inventory/graph surfaces (`IDEA-0039`), all strictly journal-authoritative.                                          |
| 3   | **Mobile / Touch Native (Android Kotlin + Jetpack Compose, then iOS)**  | `#7938`, `#1831`, `doc/2026-11-08T22-06-00Z_design_id_android_client`                      | `selection-grid` (tap-to-select + named actions), `timeline`, `tree`, `toast`, `rich-editor` (IME-isolated) | Local-first thick mobile shell around Rust client core; merges/unmerged Compose semantics verified under TalkBack (`research-clients.md:26`); offline journal replay across process death.                              |
| 4   | **Voice & Screen-Reader-First Shell (`id-a11y-voice`)**                 | `IDEA-0024` (`speech.*`), `research-clients.md:37`                                         | `audio-cue`, `timeline`, `tree`, `selection-grid` (object index), `form`, `command-palette`                 | Linear ARIA-tree + conversational voice navigation where every visual canvas/board exposes its canonical semantic object index; pairs `speech.transcribe`/`synthesize` under per-use OS + ID consent.                   |
| 5   | **E-Ink & Constrained Embedded Presenter (`id-hw-shell` / ESP32)**      | `#13632`, `#13643`, `#5783`, `#6298`, `IDEA-0292`, `id-hw-shell`                           | `card`, `progress`/`meter`, `selection-grid` (paged), `form` (confirm/act), `sparkline`                     | Ultra-low-power glance cards and hardware confirmation pads; partial framebuffer strip flushing (`240×20` RGB565 = `9,600 B`, `research-clients.md:61`) via bridge-fed semantic diffs with zero local Roc/Bevy runtime. |

### 6.2 Deep Architecture: 120fps Kitty Graphics Terminal + Companion Platform Server (`IDEA-0448`)

#### Motivation & Existing Baseline on `main`

On `main` (`0625e277`), `pkgs/id/crates/id-worlds/src/kitty_graphics.rs` already ships Slice 1 of the Kitty stills pipeline (`#13623`): direct transmission (`t=d`) chunked at `CHUNK_CHARS = 4096` base64 bytes, `PayloadClass::{Png (f=100), Rgba (f=32), RgbaZlib (f=32,o=z)}`, placement (`a=p`), delete (`a=d,d=I`), quiet mode (`q=2`), and `GraphicsGate` requiring both startup probe bit AND per-class `a=q` `OK` (`query_id` 41/42/43). `pkgs/id/crates/id-worlds/src/world_ssh/kitty.rs` ships `kitty-disambiguate-v1` (`CSI > 1 u` push, `CSI ? u` post-push verify, `CSI < u` pop).

However, `kitty_graphics.rs:11-30` explicitly omits **shared memory (`t=s`)**, **animation/dirty-rect frame updates (`a=f`/`a=c`)**, **Unicode placeholders (`U=1`, `U+10EEEE`)**, and **synchronized output (`CSI ? 2026 h/l`)**—and `id-tui-shell` currently runs without a separated heavy-compute companion process. Direct base64 `t=d` over a PTY cannot sustain 120 fps at 720p/1080p:

- A single `1280 × 720` RGBA32 frame is `3,686,400 bytes` (`3.52 MiB`); base64-encoded (`× 4/3`) it becomes `4.92 MB` (~1,200 APC chunks) per frame, or **`590 MB/s`** of PTY escape-sequence parsing at 120 fps!
- Conversely, transferring via **POSIX shared memory (`t=s`)** sends only a ~72-byte APC escape sequence per frame over the PTY while the terminal emulator maps the pixel buffer straight from RAM into GPU texture memory!

#### Verified Kitty Protocol Primitives (Sourced from `kovidgoyal/kitty` & `contour-terminal/contour`)

1. **Shared Memory Transmission (`kovidgoyal/kitty/docs/graphics-protocol.rst:405-467`):**
   - Syntax: `ESC _ G a=T,t=s,f=32,s=<w>,v=<h>,i=<id>,p=<pid>,c=<cols>,r=<rows>,C=1,q=2;<base64(/shm_name)> ESC \`
   - Supports sub-slice reads via `S=<bytes>,O=<offset>` (`graphics-protocol.rst:460-467`).
   - **Critical Verified Protocol Invariant (`graphics-protocol.rst:420-422`):** _"The terminal emulator must read the data from the memory object and then unlink and close it on POSIX and just close it on Windows."_
   - **Architectural Consequence:** A naive companion _cannot_ hand Kitty a single static `/id-framebuf` SHM name and keep overwriting it—Kitty immediately `shm_unlink()`s the name after reading frame 1, causing `ENOENT` on frame 2! Therefore, the **terminal client** maintains a persistent `memfd` / ring buffer with the local companion, and for each presented frame creates a short-lived POSIX SHM segment (`shm_open("/id-kty-<sid>-<seq>", O_RDWR|O_CREAT|O_EXCL, 0600)` or platform-compliant name), writes/copies or sub-slices the frame (or dirty rect), emits the `t=s` APC, and relies on Kitty to `shm_unlink()` upon read (plus a 2-second orphan reaper if Kitty stalls or disconnects).
2. **Dirty-Rect Frame Updates & In-Terminal Blitting (`graphics-protocol.rst:1051-1182`):**
   - Instead of re-uploading all `3.52 MiB` when only sprites move, `a=f,i=<id>,r=1,x=<dx>,y=<dy>,s=<dw>,v=<dh>,X=1,t=s|d,f=32,q=2` replaces a rectangular region `(dx,dy,dw,dh)` directly in root frame `r=1` (`X=1` = pixel replacement, no alpha blend overhead).
   - `a=c,i=<id>,r=<src_frame>,c=<dst_frame>,w=<w>,h=<h>,X=<sx>,Y=<sy>,x=<dx>,y=<dy>,C=1` blits pre-uploaded sprite-sheet tiles stored in gapless frames (`z=-1`) onto the active canvas frame inside the terminal's own memory—turning tilemap/sprite games into ~60-byte escape commands!
3. **Tear-Free 120 Hz Framing — Synchronized Output Mode (`contour-terminal/contour/docs/vt-extensions/synchronized-output.md`):**
   - Query once at startup via DECRQM `CSI ? 2026 $ p`; supported if terminal replies DECRPM `CSI ? 2026 ; 1 $ y` or `CSI ? 2026 ; 2 $ y`.
   - Wrap every frame's image update + HUD cell overlay in **`CSI ? 2026 h` (Begin Synchronized Update) ... `CSI ? 2026 l` (End Synchronized Update)** so the terminal atomically swaps the pixel layer and text/HUD overlay on a single VSync boundary with zero tearing.
4. **Full Game Input — Kitty Keyboard Protocol (`kovidgoyal/kitty/docs/keyboard-protocol.rst:294-326`):**
   - Upgrade `world_ssh/kitty.rs` from `CSI > 1 u` (disambiguate only) to **`CSI > 3 u`** (`0b01` disambiguate + `0b10` report press/repeat/release events, required for smooth 120 fps directional hold/release in Bevy/arcade games!), verified with `CSI ? u` and popped cleanly on exit with `CSI < u`.
5. **Multiplexer Compatibility (`graphics-protocol.rst:721-747`):**
   - When running inside `tmux` or an ID split pane that needs cell-clipped graphics, query `e=T,U=1` and create a virtual placement `ESC _ G a=p,U=1,i=<id>,c=<cols>,r=<rows>,q=2 ESC \` painted with `U+10EEEE` Unicode placeholder cells.

#### Two-Process Split Architecture & 8.33 ms (120 fps) Frame Budget

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│  ZONE 3: LIGHTWEIGHT TERMINAL CLIENT (`id-tui-shell --kitty-client`)         │
│  • Zero DLL loaders, zero GPU/Bevy deps, zero ambient FS access              │
│  • Strictly allowlisted terminal emitter (GraphicsGate + CSI ?2026 + SGR)    │
│  • Rejects `t=f` (arbitrary file path) and unsafe OSC (52/8/7) from companion│
│  • Owns Kitty keyboard (`CSI > 3 u`), mouse, resize, local HUD fallback      │
└───────────────────────────────▲─────────────────────────┬────────────────────┘
                                │ `id-companion/1` Wire   │
          Local Fast Path:      │  • Reliable Ctrl Stream │  Remote Path:
          Unix Seqpacket +      │  • Frame Plane          │  iroh QUIC (ALPN `/id-comp/1`):
          memfd / POSIX shm     │    (Local SHM fd OR     │  • Bi-stream: Ctrl + Input + HUD
                                │     QUIC Datagrams)     │  • RFC 9221 Datagrams: Tiles/Video
┌───────────────────────────────┴─────────────────────────▼────────────────────┐
│  ZONE 2: COMPANION PLATFORM PROCESS (`id-companion-srv`, local OR remote)    │
│  • Runs in server role (same protocol local or over iroh!)                   │
│  • Hosts heavy engines: Bevy (`id-bevy-presenter`), approved native DLLs     │
│    (`#5964`), GPU headless rasterizer (wgpu/Vulkan/Metal or software)        │
│  • Holds world-scoped `cap-std` / OS sandbox (seccomp/Landlock on Linux)     │
│  • Connects to World Host over `/id-world/1` (journal-authoritative `#5781`) │
└───────────────────────────────▲─────────────────────────┬────────────────────┘
                                │ `/id-world/1` (iroh/WS) │
┌───────────────────────────────┴─────────────────────────▼────────────────────┐
│  ZONE 1: UNTRUSTED WORLD / GUEST RUNTIME (`id-worlds`, Wasmtime / ECS Host)  │
│  • Pure Roc guest (`Plaza v1`) or authoritative ECS simulation (§7)          │
│  • Admitted journal is sole authority; guest never touches terminal escapes  │
└──────────────────────────────────────────────────────────────────────────────┘
```

**Target 120 fps (`8.33 ms`) Local Frame Budget Breakdown `[Speculation — target budget for §7/§6.4 benchmark verification]`:**

| Stage                                                                     | Target Budget (`1280×720` RGBA32) | Engineering Mechanism                                                                                                                                 |
| ------------------------------------------------------------------------- | --------------------------------: | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1. Input ingest + companion Bevy/ECS fixed-step + headless render         |                      `<= 4.50 ms` | Decoupled `FixedUpdate` + GPU headless `wgpu` readback (double-buffered PBO/staging ring to avoid GPU pipeline stall) or CPU tile rasterizer.         |
| 2. Dirty-rect diff + SHM handoff (`memfd` → ephemeral `/id-kty-*` SHM)    |                      `<= 0.80 ms` | Full `3.52 MiB` RAM `memcpy` takes `~0.25–0.35 ms` at `10–14 GB/s` DDR5; dirty-rect copy is `< 0.1 ms`. Control message is 32 bytes over Unix socket. |
| 3. Terminal client APC framing + `CSI ? 2026 h/l` flush                   |                      `<= 0.30 ms` | ~120 bytes written to stdout TTY fd (single `writev` syscall).                                                                                        |
| 4. Kitty terminal `shm_open` + `shm_unlink` + OpenGL/Metal texture upload |                      `<= 2.20 ms` | Zero base64 decode, zero zlib inflate; direct `glTexSubImage2D` upload on dirty rect or full frame.                                                   |
| 5. Scheduling jitter headroom                                             |                         `0.53 ms` | Total `= 8.33 ms` (`120.0 Hz`).                                                                                                                       |

#### Concrete Wire Protocol (`id-companion/1`)

1. **Reliable Control Stream (Local Unix Domain Socket OR Remote iroh QUIC Bi-Stream, ALPN `/id-comp/1`):**
   - `CompHello { protocol_v: 1, session_cap_hash, kitty_probe: { graphics_classes, sync_output_2026, keyboard_flags, unicode_placeholders, local_shm_ok }, viewport: { cols, rows, cell_px_w, cell_px_h, max_fps } }`
   - `CompReady { negotiated_tier: LocalShm | QuicZstdTiles | QuicVideo | Halfblock | SemanticOnly, blob_cache_budget_bytes }`
   - `InputEvent { seq: u64, client_ts_us: u64, kind: Key{code,mods,event_type:Press|Repeat|Release} | Mouse{x_px,y_px,btn,kind} | Resize{...} | SemanticAction{id,action} }`
   - `SpriteAtlasUpload { asset_hash: [u8;32], image_id: u32, width, height, format, payload_or_blob_ref }` — **Solves `#1071`'s zero-second-round-trip blob caching:** companion checks the terminal's announced LRU `asset_hash` bloom/set before transmitting; on cache hit it sends only `a=c`/`a=p` placement IDs, and on miss it pushes the sprite bytes _proactively_ alongside the frame instead of making the terminal request them in a second RTT!
   - `HudOverlay { frame_seq: u64, semantic_diff_or_cells }` — native crisp terminal text/UI overlay rendered at `z > 0` above the graphic canvas (`z = -1`).
2. **Frame Plane:**
   - **Local Path (`LocalShm`):** Companion sends `FrameReady { frame_seq: u64, image_id: u32, rect: (x,y,w,h), format: Rgba32, shm_slot_id: u8, byte_len: u32 }` over the Unix socket; terminal client reads from the pre-mapped `memfd` ring slot (or receives an `SCM_RIGHTS` fd) and materializes the single-use `shm_open` name for Kitty `t=s`, then emits `CSI ? 2026 h` + APC + HUD + `CSI ? 2026 l` and returns `FrameAck { frame_seq }` for backpressure pacing.
   - **Remote Path (iroh QUIC Unreliable Datagrams — RFC 9221, verified in `n0-computer/iroh/iroh/src/endpoint/connection.rs:918,995,1038`):** Uses `Connection::send_datagram` / `read_datagram` bounded strictly below `Connection::max_datagram_size()` (typically `~1,200 B` MTU-safe payload). Each datagram carries a 20-byte header `{ frame_seq: u32, tile_id: u16, frag_idx: u8, frag_count: u8, rect: (u16,u16,u16,u16), codec: ZstdRgba | Png | Qoi | Av1Intra }` + payload. **Why unreliable datagrams?** On packet loss at 60 fps, QUIC streams would suffer head-of-line blocking stalling newer frames behind an obsolete frame; with RFC 9221 datagrams, the terminal simply discards incomplete older `frame_seq` tiles as soon as a newer complete `frame_seq` arrives, while reliable input & HUD updates flow uninterrupted on the QUIC control stream!

#### Trust Boundary & Security Invariants

- **Terminal Client Never Loads Untrusted Code:** Even when a world uses a Bevy engine or dynamic server-compiled DLL (`#5964`), that code executes exclusively inside **Zone 2 (Companion)**—never inside the user's terminal process.
- **Strict Escape-Sequence Firewall in Zone 3:** The companion **never** emits raw terminal bytes directly to the user's TTY! It sends structured `FrameReady` / `HudOverlay` messages; the lightweight terminal client itself generates all APC/CSI escape sequences from scratch (extending `kitty_graphics.rs:24-26`'s rule: _"presenter-owned pixels, never guest-supplied escape bytes"_). Specifically:
  - **Ban `t=f` and `t=t`:** A remote or untrusted companion MUST NEVER supply arbitrary local file paths to Kitty (otherwise a compromised companion could induce Kitty to read `/etc/passwd` or `~/.ssh/id_ed25519` as image data or probe file existence!).
  - **Ban Unsafe OSC:** Companion cannot inject OSC 52 (clipboard write/read), OSC 8 (phishing hyperlinks), or OSC 7/133 shell spoofing; URLs go strictly through `SemanticSurface`'s `is_safe_semantic_url` validator.
- **Companion OS Sandboxing:** Local companion processes run inside a tight OS sandbox (Linux Landlock + seccomp-bpf + `cap-std` directory handles; macOS App Sandbox/Seatbelt) holding ONLY the capabilities granted in the session's `SessionCapabilityAgreement` (§5.3).

#### Remote Companion Failure Modes & 5-Tier Degradation Ladder

| Failure / Network Condition                              | Deterministic Companion + Terminal Response                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Bandwidth drop / high WAN RTT**                        | Automatic closed-loop tier stepping based on `FrameAck` EWMA RTT & datagram loss rate: **Tier A** (`120 fps` local POSIX `t=s` SHM RGBA) → **Tier B** (`60 fps` remote QUIC datagram dirty-tiles zstd/QOI → Kitty `t=d,a=f,o=z`) → **Tier C** (`30 fps` 0.5× downscaled tiles or keyframe-only video) → **Tier D** (`15 fps` 24-bit ANSI halfblock `▀` character grid — works even over legacy SSH without Kitty!) → **Tier E** (`1–5 Hz` `semantic/1` text/object-index fallback). |
| **Frame drop / slow terminal decode (backpressure)**     | Sliding window of **at most 2 in-flight frames** (`latest_sent - last_acked <= 2`). If the terminal falls behind, the companion drops intermediate frames _before_ encoding/copying (never queuing unbounded frame latency).                                                                                                                                                                                                                                                        |
| **Transient disconnect / NAT rebind (remote companion)** | iroh handles path migration transparently; if connection drops `> 1.5 s`, terminal freezes the last graphic frame, draws a native HUD banner `[Companion reconnecting… — Semantic fallback active]`, and continues displaying journal-level semantic status (or switches directly to the World Host's `/id-world/1` semantic stream). On reconnect, companion resumes from `last_applied_journal_seq` and sends one full keyframe (`a=T`) + atlas sync.                             |
| **Companion crash (OOM / GPU reset / DLL fault)**        | Terminal client stays alive (fault isolation!), pops nothing unexpectedly, displays clean crash diagnostic with exit/panic code, and offers `[Restart Companion]` or `[Continue in Semantic TUI Mode]`—zero loss of committed world state because the World Journal (Zone 1) is the sole authority (`#5781`).                                                                                                                                                                       |
| **Latency hiding (remote WAN companion)**                | Terminal client may interpolate cursor position and highlight hovered UI controls locally (pure presentation state, `research-clients.md:35`), while authoritative game state updates strictly when confirmed by the companion's journal-applied frames (zero optimistic mutation of world state).                                                                                                                                                                                  |

---

## 7. ECS Performance Architecture (`IDEA-0457`) — With Mandatory Measurement Plans

### 7.1 Diagnosing Today's Verified Scale Ceilings on `main`

From direct inspection of `pkgs/id/book/research/scale.md`, `pkgs/id/book/design/scale-hardening.md`, and `pkgs/id/crates/id-bevy-presenter/src/world_host.rs`, ID already has hard empirical measurements—and **three exact bottlenecks** that block 100s–1,000s concurrent users in a single world:

1. **Synchronous Per-Intent Disk Fsync Bottleneck:**
   - `pkgs/id/crates/id-bevy-presenter/src/world_host.rs:233-263` (`EmbeddedHost::submit`) acquires a single `Mutex<Core>` and runs synchronous `store.append(vec![delta])` on every intent (`// The position is on disk before the presenter hears of it`, L253).
   - `world_bench.rs` measured unbatched journal append+fsync at **`5,180 µs` median (~193 appends/s per world)** (`scale-hardening.md:76`). While `#8239` landed a batched `FileJournal` path (`world_store.rs:493`), naive synchronous triple/journal writes at 60 Hz across 1,000 players (`60,000` input/movement updates/s) would still saturate both disk IOPS and graph triple indexing by 2–3 orders of magnitude!
2. **Hard 256-Participant Cap & $O(N^2)$ Full-World Broadcast:**
   - `WorldLimits::default().participants = 256` (`crates/id-worlds/src/world/mod.rs:155`, cited in `scale.md:45` and `scale-hardening.md:82`), causing the `#13083` stress generator to cap the 10× (`320` members) and 100× (`3,200` members) hot-world targets at 256.
   - Today's session fan-out broadcasts every world view/event indiscriminately to all connected sessions ($O(N)$ work per event × $O(N)$ events/tick = $O(N^2)$ serialization & bandwidth!).
3. **Tail-Latency & Scheduler Contention:**
   - `scale-hardening.md:77` honestly records two target misses: many-worlds command p99 of **`4,549–5,650 ms`** against the `50 ms` target (`#557`) and `fuel_spin_isolation` ratio of **`3.8–3.9×`** against `1.10×` (`#1067`), both driven by append/lock contention rather than raw Wasm compute (note Territory frame cost is flat at `~126–148 µs` across 10k–1M journal events, `scale.md:17-19`!).

### 7.2 Archetype + Sparse-Set Hybrid ECS Storage Model

Verified directly from upstream `bevyengine/bevy` (`crates/bevy_ecs/src/component/mod.rs:762-769`), `Ralith/hecs`, and `SanderMertens/flecs`, modern high-throughput ECS engines separate components by **mutation churn vs iteration frequency**:

| Storage Strategy                                                                       | Upstream Mechanism                                                                                                                              | Ideal ID World Components                                                                                                                                            | Performance Characteristics                                                                                                                                                          |
| -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Archetype SoA Table** (`bevy_ecs::component::StorageType::Table`, `flecs`, `hecs`)   | Entities with identical component sets live in dense Structure-of-Arrays (SoA) column slices (`Vec<Position>`, `Vec<Velocity>`, `Vec<Health>`). | Long-lived, densely iterated simulation state: `IdEntityKey`, `Transform2D/3D`, `Velocity`, `Collider`, `Health`, `SpatialCell`, `GraphNodeRef`, `OwnerPrincipal`.   | Contiguous L1/L2 cache prefetching & auto-vectorization (`SIMD`); iterates 100,000+ entities in sub-millisecond time; slow (`O(C)` copy) when adding/removing components frequently. |
| **Sparse-Set Storage** (`bevy_ecs::component::StorageType::SparseSet`, `EnTT`/`specs`) | Dense packed value array + sparse entity-index indirection array; no archetype migration on add/remove.                                         | High-churn transient tags & per-tick markers: `DirtyReplication`, `PendingIntent`, `ActiveCooldown`, `SelectedBy`, `StatusEffect`, `InterestChanged`, `AwaitingAck`. | `O(1)` component insertion/removal with zero archetype table fragmentation; avoids archetype explosion when thousands of players toggle temporary states every tick.                 |
| **Relationship / Graph Index** (inspired by `flecs` Entity Relationships)              | Indexed adjacency map `(Subject, Predicate) -> SmallVec<Object>` synchronized with ID graph triples.                                            | Non-spatial world links: `InRoom(room_e)`, `MemberOf(guild_e)`, `Carries(item_e)`, `SubscribedTo(topic_e)`.                                                          | Enables `O(deg)` graph-topology interest queries without scanning all world entities.                                                                                                |

Because ID already pins `bevy_ecs 0.19.1` standalone (`clients.md:93`, `#5781 Q1`), `id-ecs-sim` can reuse `bevy_ecs` (no renderer/winit/audio dependencies, `no_std`-compatible core) directly for server-side authoritative simulation AND client-side headless projection!

### 7.3 Parallel Deterministic Fixed-Timestep Simulation Schedule

Preserving `#5781 §4` (replay determinism) and `IDEA-0361` (three-clock separation: host input sample time vs committed logical tick vs presentation interpolation time), every authoritative ECS world executes a strict **5-stage fixed-timestep pipeline** (`dt = 16.667 ms` @ 60 Hz for action worlds, or `50 ms` @ 20 Hz for MMO/social worlds):

```text
Tick N (fixed logical step dt, seeded PRNG = BLAKE3(world_seed || tick_n))
 │
 ├─ Stage 1: InputIngressSet (Sequential, lock-free MPSC ring drain)
 │   • Drain bounded client inputs received before tick cutoff (cap: max_inputs_per_client/tick)
 │   • Sort deterministically by (client_entity_id, input_seq) — zero arrival-race nondeterminism!
 │
 ├─ Stage 2: JournalApplySet (Sequential, #5781 §2.1)
 │   • Apply any external durable graph/admin mutations (joins, revokes, trades, cap grants)
 │
 ├─ Stage 3: SimFixedUpdateSet (Parallel disjoint queries + explicit ordered barriers)
 │   • 3a. Movement & Kinesthetics (parallel across disjoint entity chunks; fixed-point Q32.32 or
 │         canonicalized IEEE-754 f32 with deterministic tie-break on EntityId)
 │   • 3b. Spatial Hash Rebuild (parallel per-cell bucket build, sorted by EntityId)
 │   • 3c. Collision / Combat / World Rules (ordered deterministic reduction; emits CausalBoundaryEvents!)
 │
 ├─ Stage 4: InterestAndReplicationSet (Embarrassingly parallel across N connected sessions!)
 │   • Each worker thread processes a shard of client sessions (read-only over ECS snapshot)
 │   • Evaluates spatial + graph interest cone -> writes quantized delta-compressed packets
 │
 └─ Stage 5: AsyncCheckpointSet (Non-blocking handoff to Durable Graph Plane)
     • Enqueues Stage 3c CausalBoundaryEvents into async group-commit channel
     • Every K ticks (e.g. K=60..300, 1–5s): snapshots dirty ECS chunks via copy-on-write page table
```

**Why Determinism Survives Parallelism:** All parallel workers in Stage 3a/3b operate on strictly disjoint write sets (or write to thread-local buffers merged in ascending `IdEntityId` order in Stage 3c), and Stage 4 is 100% read-only over post-Stage-3 state. Replaying the same Stage 1+2 input log on 1 core or 16 cores yields the exact same canonical BLAKE3 world state hash!

### 7.4 Interest Management, Relevance Tiers & Delta Replication

To break the $O(N^2)$ broadcast cliff and scale smoothly past 256 participants to `1,000–2,500+` concurrent users in a single world, ID adopts a **hybrid spatial + graph-topology interest manager** drawing on classic multiplayer networking literature (Gabriel Gambetta, _"Client-Server Game Architecture"_, verified; Yahn Bernier, 2001, _"Latency Compensating Methods in Client/Server In-game Protocol Design and Optimization"_, GDC 2001 `[Bibliographic reference; full text not fetched on VM]`; Timothy Ford, 2017, _"Overwatch Gameplay Architecture and Netcode"_, GDC 2017 `[Bibliographic reference; full text not fetched on VM]`):

1. **Dual Interest Index:**
   - **Spatial Worlds (2D/3D):** Multi-resolution **Spatial Hash Grid** (e.g. `16m` fine cells + `64m` coarse cells, or loose quadtree/octree for uneven density). Updating a moving entity is `O(1)` amortized; querying an observer's radius inspects only `9` (2D) or `27` (3D) neighboring cells.
   - **Graph/Social/Room Worlds:** **Graph-Topology Interest Cones** over `flecs`-style relationship edges (`InRoom`, `SubscribedChannel`, `WithinHops(2)`), bounding each client's active working set to its current room/subgraph plus lightweight presence counters for adjacent rooms.
2. **Hard Per-Client Entity Relevance Budget (Flash-Crowd Protection):**
   - What happens when 500 players crowd into one "town square" cell? Without a cap, bandwidth explodes to $500 \times 500$.
   - The interest manager enforces a **per-client priority queue** (e.g., `max_near_entities = 64`, `max_mid_entities = 128`) scored by `score = w_interact * interacting + w_party * same_group + w_dist / (1 + d^2) + w_staleness * ticks_since_last_sent`. The staleness term guarantees round-robin starvation freedom—every player in the crowd still updates smoothly, while per-client egress stays strictly capped!
3. **Relevance-Tiered Replication Frequencies & Quantized Delta Encoding:**

| Relevance Tier                        | Scope / Criteria                                                                                      |                                       Replication Rate | Wire Encoding & Client Reconciliation                                                                                                                                                                                                                                                 |
| ------------------------------------- | ----------------------------------------------------------------------------------------------------- | -----------------------------------------------------: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Tier 0 — Near-Field / Interactive** | Within interaction radius (e.g., `< 50m`) or same active game table/room; capped at `<= 64` entities. |                     **20–60 Hz** (every 1–3 sim ticks) | Bitmask of dirty components + delta against client's `last_acked_tick` baseline + 16-bit fixed-point quantized delta positions + bit-packed enums (`~12–28 B/entity/update` `[Speculation]`); sent over iroh RFC 9221 unreliable datagrams with 2-tick client snapshot interpolation. |
| **Tier 1 — Mid-Field / Ambient**      | Secondary visibility (`50–200m`) or adjacent rooms; capped at `<= 128` entities.                      | **5–10 Hz** (round-robin phase-staggered across ticks) | Coarse quantized transform + state flags (`~8–12 B/entity/update` `[Speculation]`); smooth dead-reckoning/interpolation on client.                                                                                                                                                    |
| **Tier 2 — Far-Field / Global**       | Distant landmarks, world-wide chat, leaderboards, room population counts.                             |                         **0.5–1 Hz** (or event-driven) | Reliable QUIC stream delta records; never consumes high-frequency datagram budget.                                                                                                                                                                                                    |

4. **Resolving the 256-Participant Cap (`WorldLimits` Split):**
   - Separate `WorldLimits::max_active_capabilities` (256 default for privileged/delegated admin/builder capability chains, preserving fast ancestor-chain verification) from **`WorldLimits::max_concurrent_sessions`** (configurable per hosting shape: `64` on local laptop, `1,000`–`3,200` on ECS-enabled hosted profile) backed by lightweight `InterestSubscriber` handles (`~4–8 KB`/session).

### 7.5 Preventing the Graph Layer From Becoming the Bottleneck (Two-Plane Decoupling)

**The Core Principle:** _The graph layer is the durable, queryable, signed system of record for **meaningful world state and causal transitions**—NEVER a synchronous per-frame key-value store for 60 Hz ephemeral physics!_

```text
┌────────────────────────────────────────────────────────────────────────────┐
│ HOT PLANE (In-RAM ECS + Ring Input Log — microsecond ticks, 0 fsync)       │
│  • Authoritative `bevy_ecs` world ticking at 20–60 Hz                      │
│  • Ephemeral state: positions, velocities, projectiles, animation timers,  │
│    interest cones, replication ack bitsets                                 │
│  • Trailing RAM/WAL input ring buffer (last <= 5 seconds of sorted inputs) │
└─────────────────────┬──────────────────────────────────┬───────────────────┘
                      │ (1) Causal Boundary Events       │ (2) Async CoW Chunk
                      │     (async batched channel)      │     Snapshots (1–5s)
                      ▼                                  ▼
┌────────────────────────────────────────────────────────────────────────────┐
│ DURABLE GRAPH PLANE (Async Group-Commit Journal + Blob Store — Track B)    │
│  • Causal Boundary Events ONLY: entity spawn/despawn, item trade/transfer, │
│    ownership change, match outcome (`AppResult`), chat, cap grant/revoke   │
│  • Group-committed via `#8239` batched append every 10–50 ms (or immediate │
│    flush ONLY for transactional barriers like currency/item escrow!)       │
│  • Periodic ECS dirty-chunk delta snapshots stored as BLAKE3 blobs         │
│    (`IDEA-0450`) linked by signed journal head (`IDEA-0449`)               │
│  • Read-only Graph Queries (Track C) read from the latest committed        │
│    projection without EVER taking a lock on the hot ECS tick loop!         │
└────────────────────────────────────────────────────────────────────────────┘
```

**Crash & Replay Proof:**

- Suppose a 60 Hz ECS world with 1,000 players crashes at tick `T = 12,487`.
- The Durable Graph Plane holds: (a) the latest periodic ECS snapshot blob at tick `T_snap = 12,300` (`3.1 s` earlier), plus (b) the group-committed input/causal log for ticks `12,301..12,480` (at most `<= 100 ms` of trailing un-flushed inputs lost unless an explicit transactional flush barrier ran, which fsyncs before replying!).
- On recovery, the host loads snapshot `12,300` (`< 20 ms`), replays the `180` deterministic input ticks (`< 50 ms`), and restores the exact ECS world state + every durable causal boundary event—while reducing graph triple writes from `60,000/s` to **`~20–200` batched causal commits/s** (a `300–3,000×` write amplification reduction `[Speculation — to be empirically validated in §7.6]`)!

### 7.6 Mandatory Benchmark & Measurement Plan ("Benchmarks or It Didn't Happen")

Extending `pkgs/id/benches/world_bench.rs`, `#5891` (shared workload generator), `#5894` (standard server baseline rules: same machine class, unit-preserving), and `#6304` (deterministic seeded manifests with state-hash oracles):

#### Harness Architecture (`benches/ecs_scale_bench.rs` + `tools/ecs-bot-driver`)

- **Reference Machine Classes:**
  1. **Local-First Class (P2P Laptop Baseline):** Matches `scale.md:13` (`Ryzen 7 7840U`, 16 threads, NixOS, local NVMe) — proves local friend-hosting capacity.
  2. **Hosted Server Class (CI Dedicated Baseline):** 16–32 vCPU Linux server, 64 GB RAM, NVMe, loopback + real iroh QUIC transport (`InProcess`, `LocalSocket`, `Iroh` per `#5893`).
- **Deterministic Seeded Workload Profiles (5 Runs Median + Full p50/p95/p99/p99.9 Histograms):**

| Profile ID                              | Concurrent Simulated Bots | World Entities | Behavior Mix                                                                                                                    |                      Target Tick Rate | Primary Stress Axis                                                   |
| --------------------------------------- | ------------------------: | -------------: | ------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------: | --------------------------------------------------------------------- |
| **`ecs-p1-100`**                        |                     `100` |        `2,500` | 70% active movers/actors (5 inputs/s), 20% mid-field, 10% chat/spectators; 2 causal boundary events/s/bot                       |                  `60 Hz` (`16.67 ms`) | Laptop P2P baseline + 120fps Kitty local companion parity             |
| **`ecs-p2-500`**                        |                     `500` |       `10,000` | Same mix across `1000×1000` spatial arena (10 zones)                                                                            |                  `60 Hz` (`16.67 ms`) | Breaks the 256-participant cap; tests spatial interest scaling        |
| **`ecs-p3-1000`**                       |                   `1,000` |       `25,000` | Same mix across 20 zones + live concurrent Track C graph queries (50 req/s)                                                     | `20 Hz` (`50.0 ms`) & `60 Hz` stretch | Primary 1,000-user hosted world target + graph read isolation         |
| **`ecs-p4-2500`**                       |                   `2,500` |       `50,000` | Same mix across 40 zones                                                                                                        |                   `20 Hz` (`50.0 ms`) | Identifies empirical horizontal-sharding cliff (`IDEA-0034`)          |
| **`ecs-p5-flashcrowd`** _(Adversarial)_ |                     `500` |        `5,000` | All 500 bots converge into a single `32×32` town-square cell simultaneously for 60s, then disperse (`#5892` 30s recovery check) |                   `20 Hz` (`50.0 ms`) | Proves priority-queue relevance cap prevents $O(N^2)$ egress collapse |

#### Measured Metrics & Pass/Fail SLO Gates `[Speculation — candidate SLOs to calibrate on first reference run per #5894]`

| Metric                                  | Measurement Method                                                                   | Pass/Fail SLO Gate                                                                                                                                                                                                                                                         |
| --------------------------------------- | ------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Tick Duration (`p50 / p95 / p99`)**   | `Instant::now()` around Stages 1–5 (excluding sleep), HDR histogram over 3,600 ticks | At `60 Hz` (`ecs-p1-100`, `ecs-p2-500`): `p50 <= 4 ms`, `p95 <= 8 ms`, `p99 <= 12 ms` (zero overruns > `16.67 ms`). At `20 Hz` (`ecs-p3-1000`): `p50 <= 15 ms`, `p95 <= 30 ms`, `p99 <= 42 ms`.                                                                            |
| **Replication Egress (bytes/s/client)** | Exact wire byte counter per client QUIC/socket sink                                  | Steady-state average `<= 32 KB/s/client`; `ecs-p5-flashcrowd` p99 burst `<= 128 KB/s/client` (proving $O(N \cdot k)$ cap vs $O(N^2)$).                                                                                                                                     |
| **Memory per Entity & per Session**     | Allocator tracking (`dhat`/jemalloc stats) + RSS delta                               | Dense ECS entity `<= 512 B/entity`; connected session + interest state `<= 64 KB/session` (1,000 sessions `<= 64 MiB` session overhead).                                                                                                                                   |
| **Durable Graph Commit Lag**            | Timestamp delta from Stage 3c causal event emission to group-commit fsync ack        | `p95 <= 50 ms`, `p99 <= 100 ms`; hot-tick `p99` delta `< 5%` when concurrent graph queries (`50 req/s`) run simultaneously.                                                                                                                                                |
| **Deterministic Replay Oracle**         | Re-run recorded Stage 1+2 log from snapshot `T_snap` on 1 thread vs 16 threads       | **Zero divergences** (`0` mismatched entity hashes out of 100% checked ticks; any mismatch is a hard CI failure).                                                                                                                                                          |
| **Kitty + Companion Frame Drop Rate**   | Companion `FrameReady` vs terminal `FrameAck` sequence counters over 60s             | Local SHM 120 fps (`1280×720`): `< 0.5%` dropped frames, `p99` frame-to-APC latency `<= 8.0 ms`. LAN iroh QUIC datagram 60 fps dirty-tiles: `< 2.0%` dropped frames, graceful tier step-down under artificial `5%` packet loss / `2 Mbps` netem cap with `0` input stalls. |

---

## 8. Platform Development Method & Conformance Test Kit

### 8.1 Platform Best Practices by Capability Tier (Levels 0–4)

Every ID platform—whether built in-house or by a third party (`#6299`)—targets an explicit **Capability Tier**, inheriting all guarantees of lower tiers:

| Tier        | Name & Reference Platforms                                                                                                   | Required Surface & Input Support                                                                                                                                                                                          | Architectural Conventions & Forbidden Anti-Patterns                                                                                                                                                                                                                                                                                     |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Level 0** | **Text-Only / Line-Oriented** (`roc-stdio`, `roc-gopher`, `roc-telnet` NVT, `id-hw-shell` ESP32)                             | Zero ANSI escapes (`0x1B` banned); deterministic `text_projection()`; numbered links `[1]..[N]`; single-prompt or confirm/act input.                                                                                      | **MUST:** Emit clean UTF-8 lines safe for pipes, screen readers, and bots (`#3455` Unicode Cf hygiene). **NEVER:** Assume terminal dimensions, cursor addressing, or colors carry sole meaning.                                                                                                                                         |
| **Level 1** | **Semantic UI & Navigation** (`roc-html` zero-WASM, `roc-gemini`, `id-a11y-voice`)                                           | Full 39+12 `semantic/1..2` lowering; ARIA roles preserved (`#5855` Invariant 5); multi-field forms (native `<form>` or synthesized multi-step routes); pre-connect `/.id-preflight` query.                                | **MUST:** Keep mapping tables as versioned data (`#5855` Invariant 6); preserve URL scheme allowlist; emit accessible fallbacks for every `canvas`/`chart`/`embed-slot`. **NEVER:** Inject unrequested JS or emit silent fallbacks omitted from build reports.                                                                          |
| **Level 2** | **Stateful Interactive & Session-Managed** (`roc-world`, `id-tui-shell`, `roc-ssh`, `roc-web-wasm`)                          | Full `/id-world/1` shell contract; `Screen` + `Semantic` + `Form` + `Widget/1`; `WasmSessionPool`/`world_mux` backgrounded sessions; `CompositionMode::Embed` strict isolation; `#12921` baseline store & change notices. | **MUST:** Separate three clocks (`IDEA-0361`); preserve logical focus identity across view refreshes (`research-clients.md:35`); enforce `isolation_boundary_violation` on cross-embed IPC. **NEVER:** Let display cadence alter simulation state or leak child caps to an `Embed` parent.                                              |
| **Level 3** | **Rich Media, High-FPS Graphics & Native Engines** (Kitty+Companion `IDEA-0448`, Bevy GUI `#15022`, Android Compose `#7938`) | Hardware/GPU presentation (`canvas`, `viewport-2d`, `audio-cue`, `scene`, `media/1`), Kitty `t=s`/`a=f`/`CSI ? 2026`/`CSI > 3 u` or native windowing, explicit asset decode bounds (`#5970`, `#5971`).                    | **MUST:** Run heavy engines/DLLs behind the journal-authoritative boundary (`#5781`) or companion trust split (§6.2); probe capabilities (`GraphicsGate`, DECRQM) before emitting sequences; declare specializations honestly (§2). **NEVER:** Trust companion/guest raw escape bytes or allow `t=f` arbitrary file reads.              |
| **Level 4** | **Privileged / Composed Custom Platforms** (`id-composer` `#14056`, scoped HTTP, isolated FS, native DLLs `#5964`)           | Dynamic/bespoke capability composition (`pf.*` omission gate), Plan 9/`openat2`/`cap-std` scoped FS, allowlisted SSRF-proof HTTP, compound-risk disclosure, signed `CapabilityBundleReceipt`.                             | **MUST:** Certify `composable[target] == yes` with per-cap seeded-fake conformance suite (`#14056 §8.4`); enforce three-level narrowing (Composition → Declaration → Grant); audit every effect invocation (`#1063`). **NEVER:** Ship a universal host with escape hatches (`raw Js`, ambient `std::fs`) as a certified composable cap. |

### 8.2 Machine-Runnable Conformance Test Kit Spec (`id-platform-conformance`)

Extending `pkgs/id/contract/shell-suite.v1.json` (currently 5 shells: `terminal`, `browser`, `native`, `hardware`, `tui`), `#12821`, and `id-render`'s `#5855` golden corpus, every new or modified platform must pass a single deterministic CLI harness:

```bash
id platform conformance run \
  --target <platform-id> \
  --tier <0..4> \
  --binary <path-or-endpoint> \
  --report-json target/conformance-report.json
```

**Six Mandatory Conformance Suites (Hard Pass/Fail Gates):**

1. **Suite C1 — Capability Honesty & Negative Security Probes:**
   - Attempts to invoke every registered capability _outside_ the test world's granted minimal bundle → asserts 100% deterministic `cap_denied` / compile-time omission (zero executions, zero host side effects).
   - For `fs.scoped` platforms: executes automated CWE-22 torture suite (`../escape`, `/etc/passwd`, NUL byte, pre-planted symlink pointing outside `dirfd`, `/proc/self/environ`, quota overflow +1 byte) → asserts 100% fail-closed refusal.
   - For `http.fetch` platforms: tests exact host mismatch, subdomain spoof (`evil.api.weather.gov`), alternate port (`:8443`), `302` redirect to `127.0.0.1` / `169.254.169.254`, `file://` URL, credential URL (`user:pass@`), and oversized body → asserts 100% blocked.
   - For `Embed` containers: attempts direct `ipc.call` across `CompositionMode::Embed` boundary → asserts `isolation_boundary_violation`.
2. **Suite C2 — Component Semantics, Accessibility & Degradation Oracle:**
   - Feeds a canonical 51-component golden fixture (all 39 base kinds + 12 `semantic/2` kinds) through the platform.
   - Asserts: (a) every element's required ARIA/accessibility role & accessible label survives lowering (`#5855` Invariant 5); (b) zero forbidden control/escape bytes in Level 0 `text_projection()`; (c) every interactive action in the source remains reachable and triggers the exact same durable journal event (`research-clients.md:31`); (d) removing all `conditional` blocks leaves a 100% completable app (`#5854 §5`).
3. **Suite C3 — Specialization Disclosure Honesty:**
   - Differential black-box check: runs a test world declaring `default_equivalence = "identical-rules"` and attempts undeclared raw CSS, `Set-Cookie`, Gemini status `60`, and Kitty APC output → platform host MUST block or fail the build. Then runs a world with `rules-divergent` specialization → client pre-flight API MUST emit the exact blocking disclosure before `join`.
4. **Suite C4 — Pre-Flight Negotiation & `#12921` Change-Notice Oracle:**
   - Runs 12 constraint-expression fixtures (`all_of`, `any_of` lowest-risk tie-break, `prefer` left-to-right order, parameter narrowing vs widening refusal, absent optional degradation without crashes, unknown cap fail-closed).
   - Asserts byte-identical `agreement_hash` between client and server, exact `ShortfallNode` paths on refusal, and `#12921` prompt trigger on capability expansion / no prompt on narrowing (`#5999 §7` invariants 1–5, 8, 9).
5. **Suite C5 — Three-Clock & Track B Journal Replay Parity:**
   - Drives a deterministic recorded input transcript (e.g., Territory + Colony + Orbit + ECS fixture) at `0 fps` (headless), `30 fps`, and `120 fps`, plus simulated disconnect/reconnect mid-session.
   - Asserts identical canonical BLAKE3 world state hash and Track B journal head across all runs (`IDEA-0361`, `#5781 §4`).
6. **Suite C6 — Client Introspection & Dry-Run API Verification:**
   - Verifies that the platform exposes machine-readable client-side reasoning APIs:
     - `id world preflight --dry-run --world <uri> --as-platform <p> --json` (evaluates without opening a session)
     - `id world preflight --diff-platforms web,kitty,gemini,stdio <uri>` (prints side-by-side behavioral & specialization parity matrix for any world!)
     - Live `caps_inspect` frame returning active `SessionCapabilityAgreement` matching `JoinOk.confirmed_agreement_hash`.

---

## 9. Heavy-Use + Local-First P2P Invariant Verification

`PROMPT.md §0` mandates that every platform mechanism work seamlessly across **both** extremes—a single user hosting on a laptop for a friend via iroh ticket (zero central infrastructure) AND a heavy-use hosted world serving 1,000+ concurrent users with terabytes of graph and blob data—**with zero app code changes**. The matrix below proves this symmetry across every Track D subsystem:

| Track D Subsystem                              | Shape A: Local-First P2P (Laptop + Friend via Iroh Ticket, Zero Central Infra)                                                                                                                                                                                                                  | Shape B: Heavy-Use Hosted Server (1,000+ Concurrent Users, TB Graph + Blobs)                                                                                                                                                                            | Shared Invariant (Zero App Rewrite)                                                           |
| ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| **Component Catalogue (§1)**                   | Laptop `id serve` serves `semantic/1..2` directly over iroh `/id-world/1`, local HTTP, or SSH; friend's terminal, browser, or Gemini client renders identically.                                                                                                                                | Edge/hub nodes serve the exact same `semantic/1..2` IR over HTTP/WASM/iroh/Gemini/Gopher with CDN-cached content-addressed image/media blobs.                                                                                                           | Identical pure Roc `Ui.roc` app code & `semantic` wire contract.                              |
| **Specializations & Pre-Flight (§2, §5)**      | Friend pastes `id://<node_id>/<world>?ticket=...` → client opens direct P2P iroh stream (`query` phase), fetches signed `WorldPreflightManifest` directly from host laptop, runs local solver, sees exact parity card & shortfall/agreement hash. Zero central registry lookup required!        | Client queries `/.well-known/id/world/{id}/preflight` (CDN-cacheable by `manifest_digest`) or iroh `/id-world/1` `query` phase; identical local solver + `agreement_hash` handshake before `join`.                                                      | Same signed `id.specialization-manifest.v1` + identical `EvalOutcome` solver.                 |
| **Capability Expressions & Composer (§3, §4)** | Laptop `id serve` runs the exact same `id-caps` constraint evaluator + universal-host narrowed shim locally against the laptop owner's `--allow-http` / `--fs-root` ceiling; `fs.scoped(per-world-user)` maps to `~/.local/share/id/fs/wu/<hash>/` via `cap-std`/`openat2`.                     | Hosted cluster runs `id-composer` (`#14056`) producing cached bespoke-compiled profiles per `bundle_hash`, signed receipts, and multi-tenant object/NVMe-backed `fs.scoped` directories with per-tenant quotas.                                         | Same `app.toml` `[capabilities.requirements]` AST & `RocCap.optional_granted` runtime probes. |
| **Kitty + Companion Split (§6)**               | **Local companion:** Companion runs on friend's own laptop (Unix socket + POSIX `t=s` SHM → 120 fps zero-copy!) connecting over iroh P2P to host laptop's world journal; OR host laptop acts as remote companion over iroh QUIC datagrams (60 fps dirty-tiles) for a low-powered friend device. | Dedicated GPU/ECS companion farm runs server-side close to the hosted world journal, streaming 60 fps RFC 9221 QUIC dirty-tiles to remote Kitty terminals, OR users run local Bevy companions consuming only tiny `~15 KB/s` ECS deltas!                | Identical `id-companion/1` wire protocol & Zone 3 terminal escape firewall.                   |
| **ECS & Two-Plane Graph Decoupling (§7)**      | Single-process laptop `id serve` runs the exact same `id-ecs-sim` (`bevy_ecs` hot plane, 2–64 players) flushing causal boundary events & 5 s snapshots into local SQLite/redb + local `iroh-blobs` with zero external services.                                                                 | Same `id-ecs-sim` ticks 1,000+ players across 16 cores with spatial/graph interest cones, flushing batched causal commits into Redpanda/NATS/hub store + S3/R2 blob checkpoints (Track B) while read replicas serve concurrent graph queries lock-free. | Same `id-ecs-sim` deterministic 5-stage fixed-step schedule & causal boundary event contract. |

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (IDEA-0001..0457)

Phase 2 aggregation should **update these existing entries in place** rather than duplicating them:

1. **`IDEA-0001` (_Capability model: requested vs discovered-used sets_):** Extend `unblocks` and `sources` to link Track D §3.4 & §4.4—the static `used_caps.rs` scan now feeds directly into the constraint solver and automatic minimal capability-bundle generator so unused optional branches are pruned automatically.
2. **`IDEA-0002` (_ID core v1: app model and minimum capabilities_):** Cross-reference landed `app.toml` `[platforms]` (`app_manifest.rs:124-145`) and Track D §1.1's reconciled 39-element base `semantic/1.1` vocabulary as the portable Level 1 floor.
3. **`IDEA-0004` (_The provider registry and declaration lifecycle_):** Note Track D §3.3 & §4.3 extensions: parameter-narrowing schemas per provider (`http.fetch`, `fs.scoped`, `time.tick`), per-target-class `composable` certification (`#14056 §8.3`), and compound-risk disclosure rules (e.g., `fs.scoped.user + http.fetch`).
4. **`IDEA-0022` (_First provider family: `kv`, `blob`, `http.fetch`, `notify`_):** Update `http.fetch` notes with Track D §4.1's concrete zero-escape host shim (per-hop redirect allowlist via `http_fetch_entry_admits`, DNS pinning + SSRF private-IP blocklist, bounded streaming).
5. **`IDEA-0028` (_High-performance native TUI over iroh with custom presentation protocol_, `#1071`):** Cross-reference Track D §6.2 (`id-companion/1`): solves `#1071`'s zero-second-round-trip blob caching via proactive `SpriteAtlasUpload` + Kitty `a=c`/`a=p` + RFC 9221 QUIC datagram dirty-tile streaming alongside local `t=s` POSIX SHM.
6. **`IDEA-0039` (_Native GUI app, Bevy-embeddable in either direction_, `#15022`, `#1072`):** Link Track D §6.1 & §7.2: `id-bevy-bridge` / `id-bevy-presenter` share the exact `id-ecs-sim` (`bevy_ecs` `Table` + `SparseSet`) two-plane projection contract with the Kitty companion server process.
7. **`IDEA-0060` (_Capability-change diff semantics and re-approval_, `#12921`):** Extend `cap_diff::compare` and `CapNotice` to cover specialization-divergence escalations (`feature-extended` → `rules-divergent`, §2.2), narrowed parameter widenings (§3.3), and compound FS+HTTP exfiltration warnings (§4.3).
8. **`IDEA-0237` (_Kitty graphics: unicode placeholders, animation, sixel, more image formats_):** Link directly to Track D §6.2: promote `t=s` POSIX shared memory (handling immediate `shm_unlink`), `a=f` dirty-rect frame updates, `a=c` sprite composition, `U=1`/`U+10EEEE` Unicode placeholders, and `CSI ? 2026 h/l` synchronized output as prerequisites for `IDEA-0448`.
9. **`IDEA-0296` (_Feature-composition plan and Roc composer_, `#14056`):** Cross-reference Track D §4.1–§4.4 concrete custom platform compositions (`id-term-http-scoped`, Plan 9/`openat2` `fs.scoped` 3-scope isolation, FS+HTTP non-escalation, and automatic minimal bundle generation from `CapExpr`).
10. **`IDEA-0350` (_Grant-page rendering and live connect wiring_, `#14050`):** Integrate Track D §2.5 Pre-Connect Parity Card and §5.3 live `SessionCapabilityAgreement` inspection drawer.
11. **`IDEA-0352` (_`id-render` first consumer_):** Reconcile status—`id-render::lower_semantic` is now live in `id-web` (`/native/{app}`) and `id-platform-{html,gopher,gemini}` via PR `#18429`! Remaining work is wiring the compile-time `#5849` `lower.rs`/`lower_native.rs`/`lower_gui.rs` path and eliminating the 10 fallthrough arms in `lower_semantic.rs:554-566` (§1.1).
12. **`IDEA-0357` (_Semantic presentation: one tagged state, many renderers_):** Refine with Track D §1.1–§1.4: reconcile `vocabulary.rs` vs `ALLOWED_SEMANTIC_KINDS` (`39` base elements) and add the 12 `semantic/2` cross-platform component kinds with per-platform rendering & degradation matrices across all 7 wire targets.
13. **`IDEA-0358` (_Shells v2: native/TUI completion, GA packaging, conformance_, `#6279`, `#6297`, `#12819`, `#12821`):** Extend `#12821`'s conformance scope with Track D §8.2's 6-suite `id-platform-conformance` kit covering capability honesty, specialization disclosure, pre-flight, and 3-clock replay parity.
14. **`IDEA-0446` (_Capability-requirement expression language_):** Promote `status` from `"inferred"` to `"recorded"`, `kind = "half-design"`, populate `depends_on = "IDEA-0001; IDEA-0004; id-caps provider registry"`, `unblocks = "IDEA-0447; IDEA-0296; automatic minimal capability bundles; client pre-flight"`, and point `sources` to this Track D record §3 (formal EBNF grammar, TOML/CBOR AST, parameter narrowing, deterministic Rust solver, `RocCap.optional_granted` probe ABI).
15. **`IDEA-0447` (_Platform specialization declaration and client pre-flight_):** Promote `status` from `"inferred"` to `"recorded"`, `kind = "half-design"`, populate `depends_on = "IDEA-0446; IDEA-0060; #5854 per-target composition; shell-contract.v1.json"`, `unblocks = "IDEA-0350; honest multi-platform worlds; Phase 3 App Development demo"`, and point `sources` to this Track D record §2 & §5 (4 divergence severity tags, `id.specialization-manifest.v1`, 4-transport pre-connect API, structured `PreflightRefusal` & `SessionCapabilityAgreement`).
16. **`IDEA-0448` (_Kitty terminal + companion-process platform_):** Promote `status` from `"inferred"` to `"recorded"`, `kind = "half-design"`, populate `depends_on = "IDEA-0237; IDEA-0028; IDEA-0039; IDEA-0446; IDEA-0447"`, `unblocks = "120fps terminal Bevy worlds; remote GPU/engine companion hosting"`, and point `sources` to this Track D record §6.2 (`id-companion/1` wire protocol, POSIX `t=s` SHM with immediate-unlink handling, `CSI ? 2026 h/l`, RFC 9221 QUIC datagrams, 3-zone trust boundary, 5-tier degradation ladder).
17. **`IDEA-0457` (_ECS execution model for large simulations_):** Promote `status` from `"inferred"` to `"recorded"`, `kind = "half-design"`, populate `depends_on = "IDEA-0035; IDEA-0038; IDEA-0361; #5781 Bevy bridge; #8239 batched journal append"`, `unblocks = "1000-user single-world simulations; resolving 256-participant cap; #13088 100x feasibility"`, and point `sources` to this Track D record §7 (`bevy_ecs` `Table`+`SparseSet` hybrid, deterministic 5-stage fixed-step schedule, spatial+graph interest management, two-plane ECS/graph decoupling, 5-profile multi-bot benchmark harness).

### New Candidate Inventory Entries (TOML)

```toml
[[idea]]
id = "IDEA-TD-01"
title = "Reconcile id-render #5849 vocabulary.rs with runtime semantic/1 ALLOWED_SEMANTIC_KINDS and complete 10 fallthrough lowerers"
statement = "Unify the 32-element #5849 compile-time registry (including settings) with the 38-element semantic/1 wire vocabulary (code, pre, divider, panel, split, status-bar, embed-slot) into one data-driven 39-element table and implement dedicated lowering arms for dialog, menu, menu-item, toolbar, sidebar, tabs, tab, master-detail, detail, and preference across HTML, terminal, Gopher, and Gemini."
area = "clients-and-shells"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#11-ground-truth-audit-of-ids-landed-vocabulary-main--0625e277", "pkgs/id/crates/id-render/src/vocabulary.rs", "pkgs/id/crates/id-render/src/lower_semantic.rs", "pkgs/id/crates/id-core/src/world_presentation/semantic.rs"]
depends_on = "IDEA-0357"
unblocks = "IDEA-TD-02; IDEA-0352; Phase 3 Platform & App Development chapters"

[[idea]]
id = "IDEA-TD-02"
title = "semantic/2 cross-platform component expansion (12 new portable component kinds with 7-platform degradation)"
statement = "Extend Ui.roc, WorldSurface::Semantic, and id-render with 12 new cross-platform component kinds (canvas/pixel-grid, selection-grid/board, tree/outline, timeline/stream, diff, progress/meter, command-palette, viewport-2d/map, audio-cue/media-player, toast/badge, rich-editor, sparkline/chart), each carrying mandatory ARIA semantics and deterministic degradation rules across Web, WASM, Kitty TUI, plain stdio, Gemini, Gopher, and Telnet/SSH."
area = "clients-and-shells"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#14-part-b--12-proposed-new-cross-platform-component-kinds-semantic2-candidates"]
depends_on = "IDEA-TD-01; IDEA-0357; #6010 semantic cell tags; #6012 visual feature cost ranking"
unblocks = "IDEA-0452; IDEA-0448; IDEA-0039; voice/screen-reader shell; embedded presenters"

[[idea]]
id = "IDEA-TD-03"
title = "Four-tier behavioral-divergence severity tags and signed specialization manifest (id.specialization-manifest.v1)"
statement = "Extend app.toml and signed graph release records with machine-verifiable runtime specialization declarations tagged cosmetic-only, ergonomic-enhanced, feature-extended, or rules-divergent, enforcing host-side rejection of undeclared raw HTTP headers/cookies, raw CSS, Kitty graphics, Gemini client certs, or local FS access."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#2-honest-platform-specializations-clearly-declared-idea-0447", "pkgs/id/crates/id-cli/src/app_manifest.rs"]
depends_on = "IDEA-0016; IDEA-0155; IDEA-0447"
unblocks = "IDEA-TD-04; IDEA-0060; Phase 3 App Development specialization tutorial"

[[idea]]
id = "IDEA-TD-04"
title = "Four-transport pre-connect Query API and Pre-Connect Parity Card UX"
statement = "Expose a read-only, zero-side-effect pre-connect metadata endpoint across HTTP (/.well-known/id/world/{id}/preflight), iroh/WS (/id-world/1 query-phase preflight_query frame), CLI (id world preflight), and Gemini (/.id-preflight) that drives a deterministic client Parity Card answering whether all platforms share identical world rules."
area = "clients-and-shells"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#24-pre-connect-query-api-4-transports"]
depends_on = "IDEA-TD-03; IDEA-0446; IDEA-0447; shell-contract.v1.json"
unblocks = "IDEA-0350; client pre-flight dry-run CLI"

[[idea]]
id = "IDEA-TD-05"
title = "Graceful-degradation cap_state bootstrap event and RocCap runtime grant probes"
statement = "Deliver a deterministic journaled cap_state bootstrap event under participant 0 immediately after init(seed) listing granted capabilities and optional-clause outcomes, paired with pure RocCap.optional_granted helpers so apps cleanly skip absent optional capabilities (such as local file caching) without crashing or emitting denied wants."
area = "platform-and-language"
kind = "proposal"
size = "S"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#35-graceful-degradation-contract--runtime-probe-abi"]
depends_on = "IDEA-0446; Plaza v1 ABI"
unblocks = "IDEA-0447; portable optional-capability apps"

[[idea]]
id = "IDEA-TD-06"
title = "Plan 9 / openat2 / cap-std isolated filesystem capability provider (fs.scoped: per-user, per-world, per-world-user)"
statement = "Implement a composable fs.scoped capability provider enforcing strict private-namespace confinement via cap-std::fs::Dir and Linux openat2(2) (RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV) across three isolated scopes (per-world-user default, per-world, per-user) with syntactic relative-path validation, byte/file quotas, and no symlink creation."
area = "capabilities"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#42-example-2-isolated-file-access-platform-scopes-plan-9--openat2--cap-std"]
depends_on = "IDEA-0004; IDEA-0446; IDEA-0296"
unblocks = "IDEA-TD-07; IDEA-TD-08; Phase 3 App Development per-app folder tutorial; Track B storage abstraction"

[[idea]]
id = "IDEA-TD-07"
title = "Terminal + Scoped HTTP (curl) custom composed Roc platform profile (id-term-http-scoped@1)"
statement = "Compose a terminal Roc platform identical to roc-world except exposing a scoped pf.HttpFetch module enforced by exact host[:port] allowlists (id_caps::http_fetch_url::http_fetch_entry_admits), path-prefix and method filters, DNS pinning with private-IP SSRF blocking, per-hop redirect re-validation, bounded streaming, and #1063 audit logging."
area = "platform-and-language"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#41-example-1-terminal--scoped-http-curl-platform", "pkgs/id/crates/id-caps/src/http_fetch_url.rs"]
depends_on = "IDEA-0296; IDEA-0022; IDEA-0446"
unblocks = "IDEA-TD-08; composed custom platforms"

[[idea]]
id = "IDEA-TD-08"
title = "Compound-risk exfiltration disclosure and automatic server-side minimal capability-bundle synthesis"
statement = "Extend id-caps::cap_diff with compound-risk escalation rules (e.g., flagging fs.scoped(per-user) + http.fetch as a cross-world exfiltration vector) and extend id-composer (#14056) to synthesize the exact minimal BLAKE3-hashed capability bundle and signed CapabilityBundleReceipt directly from a world's evaluated CapExpr and static used_caps set."
area = "capabilities"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#43-example-3-combined-file--http-composition-non-escalation--exfiltration-honesty", "doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#44-example-4-server-side-automatic-minimal-capability-bundle-generation"]
depends_on = "IDEA-0001; IDEA-0060; IDEA-0296; IDEA-0446; IDEA-TD-06; IDEA-TD-07"
unblocks = "Zero-ambient-capability hosted and P2P world execution (building on landed #12640 runtime feature-object attachment)"

[[idea]]
id = "IDEA-TD-09"
title = "Explainable Pre-Flight Shortfall Tree and mutually inspectable SessionCapabilityAgreement handshake"
statement = "Add a deterministic pre-flight solver returning either a structured ShortfallNode refusal tree with remediation hints or a BLAKE3-hashed SessionCapabilityAgreement confirmed in JoinOk, inspectable live via caps_inspect frames, and wired into #12921 BaselineStore for mid-session/reconnect upgrade notices."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#5-client-pre-flight-negotiation"]
depends_on = "IDEA-0446; IDEA-0447; IDEA-0060; IDEA-TD-04"
unblocks = "IDEA-0350; IDEA-TD-15"

[[idea]]
id = "IDEA-TD-10"
title = "Kitty Graphics fast-path extensions: POSIX SHM (t=s with immediate-unlink ring), dirty-rect frames (a=f/a=c), sync output (?2026), and Kitty keyboard release events (CSI > 3 u)"
statement = "Extend id-worlds::kitty_graphics and world_ssh::kitty beyond direct PNG/RGBA stills to support ephemeral POSIX shm_open transfers (handling Kitty's mandatory immediate shm_unlink), dirty-rectangle a=f and sprite-composition a=c updates, DECRQM-gated synchronized output (CSI ? 2026 h/l), U+10EEEE Unicode placeholders, and Kitty keyboard press/repeat/release events (CSI > 3 u)."
area = "clients-and-shells"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#62-deep-architecture-120fps-kitty-graphics-terminal--companion-platform-server-idea-0448", "pkgs/id/crates/id-worlds/src/kitty_graphics.rs", "pkgs/id/crates/id-worlds/src/world_ssh/kitty.rs"]
depends_on = "IDEA-0237"
unblocks = "IDEA-0448; IDEA-TD-11"

[[idea]]
id = "IDEA-TD-11"
title = "Two-process Companion Wire Protocol (id-companion/1) with local Unix/SHM fast path, remote iroh RFC 9221 QUIC datagrams, and terminal escape firewall"
statement = "Implement the id-companion/1 protocol separating a zero-DLL lightweight Kitty terminal client (enforcing a strict escape-sequence firewall that bans t=f file reads and unsafe OSC) from a sandboxed local or remote companion platform server running Bevy/heavy engines, with proactive SpriteAtlasUpload caching, RFC 9221 unreliable QUIC datagram dirty-tile streaming, and a 5-tier bandwidth degradation ladder."
area = "clients-and-shells"
kind = "proposal"
size = "XL"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#62-deep-architecture-120fps-kitty-graphics-terminal--companion-platform-server-idea-0448"]
depends_on = "IDEA-0448; IDEA-TD-10; IDEA-0028; IDEA-0039; IDEA-TD-09"
unblocks = "120fps local & 60fps remote Kitty Bevy worlds; #1071; #15022"

[[idea]]
id = "IDEA-TD-12"
title = "Two-plane ECS/Graph decoupling (hot in-RAM bevy_ecs ticks + async group-committed causal boundary events & CoW snapshot blobs)"
statement = "Decouple microsecond 20-60 Hz authoritative bevy_ecs (Table + SparseSet) fixed-timestep simulation from synchronous disk/graph triple writes (replacing EmbeddedHost's synchronous per-intent fsync in id-bevy-presenter/src/world_host.rs) by persisting only batched causal boundary events via #8239 group-commit plus asynchronous copy-on-write dirty-chunk snapshot blobs linked into the Track B graph journal."
area = "worlds-and-runtime"
kind = "proposal"
size = "XL"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#72-archetype--sparse-set-hybrid-ecs-storage-model", "doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#75-preventing-the-graph-layer-from-becoming-the-bottleneck-two-plane-decoupling", "pkgs/id/crates/id-bevy-presenter/src/world_host.rs"]
depends_on = "IDEA-0457; IDEA-0361; #5781 Bevy bridge; #8239 batched journal append; IDEA-0449; IDEA-0450"
unblocks = "IDEA-TD-13; IDEA-TD-14; 1000-user single-world hosting"

[[idea]]
id = "IDEA-TD-13"
title = "Hybrid spatial-hash/quadtree + graph-topology interest management and relevance-tiered delta replication (breaking the 256-participant cap)"
statement = "Separate WorldLimits::max_concurrent_sessions (1,000-3,200+) from max_active_capabilities (256) and implement a parallel per-session interest manager combining spatial hash grids, graph-topology cones, flash-crowd priority queues (hard per-client entity cap with staleness fairness), and 60/10/1 Hz quantized delta replication over RFC 9221 QUIC datagrams."
area = "worlds-and-runtime"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#74-interest-management-relevance-tiers--delta-replication", "pkgs/id/book/research/scale.md"]
depends_on = "IDEA-TD-12; IDEA-0457; #15056"
unblocks = "IDEA-TD-14; #13088 100x feasibility; #6305 growth policy"

[[idea]]
id = "IDEA-TD-14"
title = "Multi-bot ECS & Kitty companion benchmark harness (100/500/1000/2500 clients + flash-crowd SLO suite)"
statement = "Extend world_bench.rs and the #5891/#6304 deterministic workload generator with five seeded multi-bot ECS profiles (100, 500, 1000, 2500 concurrent clients plus 500-bot town-square flash-crowd) and a Kitty SHM/QUIC frame-drop harness measuring tick p50/p95/p99, bytes/s/client, memory/entity, graph commit lag, deterministic replay parity, and frame drops against explicit CI SLO gates."
area = "operations"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#76-mandatory-benchmark--measurement-plan-benchmarks-or-it-didnt-happen"]
depends_on = "IDEA-TD-12; IDEA-TD-13; IDEA-0053; IDEA-0055; IDEA-0035"
unblocks = "Verified 1000-user scale claims; #6304; #6307; #5685 regression gates"

[[idea]]
id = "IDEA-TD-15"
title = "Machine-runnable 6-suite Platform Conformance Test Kit (id-platform-conformance) and dry-run platform diff CLI"
statement = "Build id-platform-conformance (extending shell-suite.v1.json, #5855, and #12821) covering capability honesty & CWE-22/SSRF negative probes, 51-component ARIA/degradation parity, specialization disclosure honesty, pre-flight & #12921 change-notice oracles, three-clock replay parity, and client dry-run/cross-platform diff CLI (id world preflight --diff-platforms)."
area = "operations"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#82-machine-runnable-conformance-test-kit-spec-id-platform-conformance", "pkgs/id/contract/shell-suite.v1.json"]
depends_on = "IDEA-TD-01; IDEA-TD-03; IDEA-TD-09; IDEA-0358"
unblocks = "Third-party shells (#6299); Phase 3 Platform Development chapter certification; hardware shells (#6298)"
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Verified live as `OPEN` on `developing-today/code` (`2026-12-02`, 19 live open issues):

| Open Issue                                                                     | Title (Live Verified)                                                                                                      | Track D Research Link / Action to Comment                                                                                                                                                                                                                                                            |
| ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`#14056`**                                                                   | `id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer as a feature`    | Link Track D §4.1–§4.4 (`IDEA-TD-06`, `IDEA-TD-07`, `IDEA-TD-08`): concrete terminal+HTTP, 3-scope `fs.scoped`, compound FS+HTTP non-escalation, and automatic minimal capability-bundle synthesis driven by `CapExpr`.                                                                              |
| **`#12921`**                                                                   | `id: implement capability-change notices — client baseline store, connect-stage comparison, notice surface (#5959 design)` | Link Track D §2.2, §4.3, & §5.3 (`IDEA-TD-03`, `IDEA-TD-08`, `IDEA-TD-09`): integrate specialization-divergence escalation (`rules-divergent`), parameter widening, and compound `fs.scoped.user + http.fetch` warnings into `cap_diff::compare` and `CapNotice`.                                    |
| **`#14050`**                                                                   | `[12921-followup] Grant-page rendering + live connect wiring`                                                              | Link Track D §2.5 & §5.3 (`IDEA-TD-04`, `IDEA-TD-09`): wire Pre-Connect Parity Card and live `SessionCapabilityAgreement` inspection drawer into the grant page.                                                                                                                                     |
| **`#1071`**                                                                    | `id: idea — native TUI client (ratatui) on the shell contract`                                                             | Link Track D §6.2 (`IDEA-0448`, `IDEA-TD-10`, `IDEA-TD-11`): provides the requested design note covering `id-companion/1` intent/byte protocol, proactive `SpriteAtlasUpload` avoiding the second RTT, Kitty `t=s`/dirty-rect frames, local vs iroh-remote modes, and relationship to `/id-world/1`. |
| **`#15022`** & **`#1072`**                                                     | `id: native GUI client — first Bevy application slice` / `id: idea — native GUI client`                                    | Link Track D §6.1 & §7.2 (`IDEA-0039`, `IDEA-TD-12`): align Bevy GUI presenter with shared two-plane `id-ecs-sim` projection and companion server role.                                                                                                                                              |
| **`#12821`** & **`#6297`**                                                     | `id(phase-14): shells v2 slice 5 — conformance suite extension to the v2 shells` / `More shells v2`                        | Link Track D §8.2 (`IDEA-TD-15`): propose extending the v2 conformance suite with capability honesty, specialization disclosure, and pre-flight suites.                                                                                                                                              |
| **`#6298`** & **`#6299`**                                                      | `More shells v3 — hardware shell` / `v4 — third-party shells`                                                              | Link Track D §6.1 & §8.1–§8.2: Capability Tier Level 0–4 guidelines and `id-platform-conformance` certification gate for hardware & third-party shells.                                                                                                                                              |
| **`#13632`** & **`#13643`**                                                    | `embedded presenter slice 1 (GC9A01)` / `Tanmatsu class A (ESP32-P4)`                                                      | Link Track D §1.4 & §6.1 (`progress`/`meter`, `sparkline`, paged `selection-grid` degradation for constrained displays).                                                                                                                                                                             |
| **`#5685`**, **`#6281`**, **`#6304`**, **`#6305`**, **`#15056`**, **`#15577`** | DoS/benchmark programme, Scale & performance hardening spine, 256 open-worlds ceiling, fair guest scheduler                | Link Track D §7.1–§7.6 (`IDEA-0457`, `IDEA-TD-12`, `IDEA-TD-13`, `IDEA-TD-14`): two-plane ECS/graph decoupling, separating `max_concurrent_sessions` from 256 cap limit, and 5-profile multi-bot ECS/Kitty benchmark plan.                                                                           |
| **`#5964`**                                                                    | `dynamic user functions — server-compiled DLLs`                                                                            | Link Track D §6.2 Trust Boundary: shows how untrusted/dynamic DLL execution lives strictly inside the sandboxed Zone 2 Companion process rather than the user's terminal client.                                                                                                                     |

_(Note on closed `#12640`: `id: implement runtime feature-object library attachment (v-next, per #6003 design note)` closed as `COMPLETED` on `2026-12-02T19:29:59Z` after `#12896`, `#14485`, `#15847`, and `#16273` merged on `main`, so only live-open `#5964` remains in the open-issue table above.)_

### New GitHub Issues to File

_(Deduplicated against all 117 live open `app/id` issues verified on `2026-12-02`; file in Phase 2 using Placeholder-ID protocol, linking `Refs #18437`.)_

1. **Issue Title:** `id(render): reconcile #5849 vocabulary.rs with runtime semantic/1 kinds and complete 10 fallthrough lowerers`
   - **Labels:** `app/id`, `kind/enhancement`, `effort/m`
   - **Linked Inventory IDs:** `IDEA-TD-01`, `IDEA-0357`, `IDEA-0352`
   - **Dependencies:** None (immediate foundation for Phase 3 book accuracy)
   - **Acceptance Criteria:**
     - `settings` added to `ALLOWED_SEMANTIC_KINDS` (`id-core/src/world_presentation/semantic.rs`) and `Ui.roc`; `code`, `pre`, `divider`, `panel`, `split`, `status-bar`, `embed-slot` added to `id-render/src/vocabulary.rs` as data rows.
     - Dedicated lowering arms implemented in `lower_semantic.rs` for all 10 currently fallthrough elements (`dialog`, `menu`, `menu-item`, `toolbar`, `sidebar`, `tabs`, `tab`, `master-detail`, `detail`, `preference`) across HTML5, terminal (ANSI + zero-ESC plain), Gopher, and Gemini.
     - Golden conformance tests pass for all 39 base elements with ARIA role preservation (`#5855` Invariant 5) and zero `0x1B` bytes in plain mode.

2. **Issue Title:** `id(render): design and implement semantic/2 cross-platform component kinds (12 portable components + 7-platform degradation)`
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Linked Inventory IDs:** `IDEA-TD-02`, `IDEA-0357`
   - **Dependencies:** `IDEA-TD-01`
   - **Acceptance Criteria:**
     - Versioned `semantic/2` schema & `Ui.roc` builders for all 12 kinds (`canvas`/`pixel-grid`, `selection-grid`/`board`, `tree`/`outline`, `timeline`/`stream`, `diff`, `progress`/`meter`, `command-palette`, `viewport-2d`/`map`, `audio-cue`/`media-player`, `toast`/`badge`, `rich-editor`, `sparkline`/`chart`).
     - Lowerers + golden corpus tests across Web HTML5, Browser WASM (`renderer.mjs`), Kitty/ANSI TUI, Plain Stdio, Gemini, Gopher, and Telnet/SSH verifying mandatory semantic/accessible fallback on every kind.

3. **Issue Title:** `id(caps): implement Capability-Requirement Expression Language (id-cap-expr/1) and RocCap runtime probe ABI`
   - **Labels:** `app/id`, `kind/feature`, `effort/m`
   - **Linked Inventory IDs:** `IDEA-0446`, `IDEA-TD-05`
   - **Dependencies:** `IDEA-0001`, `IDEA-0004`
   - **Acceptance Criteria:**
     - TOML parser + canonical CBOR AST (`CapExpr`: `AllOf`, `AnyOf`, `Prefer`, `Atom` with scoped params, depth `<= 16`, nodes `<= 256`) in `id-caps` and `app_manifest.rs`.
     - Deterministic single-pass Rust evaluator enforcing strict parameter narrowing (`http.fetch`, `fs.scoped`, `time.tick`, `kv`, `blob`, `surface.graphics`) and fail-closed unknown cap/param handling.
     - `cap_state` bootstrap event (participant `0`) + `RocCap.optional_granted` helper demonstrated in an integration test where an app requires `http.fetch` and cleanly skips absent optional `fs.scoped` with zero `cap_denied` errors.

4. **Issue Title:** `id(caps): honest platform specialization declarations (id.specialization-manifest.v1), 4-transport pre-connect API, and Pre-Flight Negotiation`
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Linked Inventory IDs:** `IDEA-0447`, `IDEA-TD-03`, `IDEA-TD-04`, `IDEA-TD-09`
   - **Dependencies:** `IDEA-0446`, `#12921`
   - **Acceptance Criteria:**
     - `[specializations]` schema in `app.toml` with 4 severity tags (`cosmetic-only`, `ergonomic-enhanced`, `feature-extended`, `rules-divergent`) packed into signed `id.specialization-manifest.v1` CBOR records; host blocks undeclared specializations.
     - Read-only pre-connect endpoints on HTTP (`/.well-known/id/world/{id}/preflight`), `/id-world/1` (`preflight_query` frame), CLI (`id world preflight`), and Gemini (`/.id-preflight`).
     - Deterministic Pre-Flight solver returning either structured `PreflightRefusal` shortfall trees + remediation hints or BLAKE3 `SessionCapabilityAgreement` verified in `JoinOk`, inspectable via `caps_inspect`, and wired into `#12921` `CapNotice` (blocking interstitial on `rules-divergent`).

5. **Issue Title:** `id(caps): implement Plan 9 / openat2 / cap-std isolated fs.scoped provider (per-user, per-world, per-world-user) and compound FS+HTTP exfiltration disclosure`
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Linked Inventory IDs:** `IDEA-TD-06`, `IDEA-TD-07`, `IDEA-TD-08`
   - **Dependencies:** `IDEA-0446`, `#14056`
   - **Acceptance Criteria:**
     - `fs.scoped` provider using `cap-std::fs::Dir` / Linux `openat2(2)` (`RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`) for `per-world-user`, `per-world`, and `per-user` roots with byte/file quotas.
     - Automated CWE-22 torture suite (path traversal, symlink escape, magic links, quota overflow) 100% fail-closed.
     - `id-term-http-scoped@1` composed profile passing per-hop redirect + SSRF blocklist tests, plus `cap_diff` compound disclosure warning when `fs.scoped(per-user)` composes with `http.fetch`, plus automatic minimal bundle hash & signed `CapabilityBundleReceipt` generation.

6. **Issue Title:** `id(tui): Kitty graphics fast-path extensions (POSIX SHM t=s, dirty-rect a=f/a=c, sync output ?2026, keyboard CSI > 3 u) and id-companion/1 two-process protocol`
   - **Labels:** `app/id`, `kind/feature`, `effort/xl`
   - **Linked Inventory IDs:** `IDEA-0448`, `IDEA-TD-10`, `IDEA-TD-11`, `IDEA-0237`
   - **Dependencies:** `#1071`, `#15022`, `IDEA-0447`
   - **Acceptance Criteria:**
     - `id-worlds/src/kitty_graphics.rs` extended with `t=s` ephemeral POSIX SHM handling (accounting for Kitty's immediate `shm_unlink`), `a=f` dirty-rect updates, `a=c` composition, `U=1` Unicode placeholders, and DECRQM-gated `CSI ? 2026 h/l`; `world_ssh/kitty.rs` supports `CSI > 3 u` press/repeat/release.
     - `id-companion/1` server + lightweight terminal client running both locally (Unix socket + SHM at 120 fps target) and remotely (iroh QUIC control stream + RFC 9221 unreliable datagrams at 60 fps dirty-tiles) with 5-tier degradation ladder and strict escape-sequence firewall (blocking `t=f` and unsafe OSC).
     - Measured 60-second soak proving `< 0.5%` local 120 fps frame drops and graceful recovery from companion disconnect/crash without losing world state.

7. **Issue Title:** `id(worlds): two-plane ECS execution architecture (bevy_ecs hot plane, spatial+graph interest management, async group-committed checkpoints) and multi-bot scale harness`
   - **Labels:** `app/id`, `kind/feature`, `kind/performance`, `effort/xl`
   - **Linked Inventory IDs:** `IDEA-0457`, `IDEA-TD-12`, `IDEA-TD-13`, `IDEA-TD-14`
   - **Dependencies:** `#5781`, `#6304`, `#15056`, `IDEA-0449`, `IDEA-0450`
   - **Acceptance Criteria:**
     - Standalone `id-ecs-sim` crate using `bevy_ecs` (`Table` + `SparseSet`), deterministic 5-stage fixed-timestep schedule, hybrid spatial-hash + graph-topology interest manager with flash-crowd priority queues, and `WorldLimits::max_concurrent_sessions` decoupled from 256 capability cap.
     - Two-plane persistence decoupling hot 20–60 Hz ticks from synchronous disk fsync (batched `#8239` causal boundary events + async CoW dirty-chunk blob checkpoints).
     - Seeded multi-bot benchmark suite (`100`, `500`, `1,000`, `2,500` clients + 500-bot flash-crowd) added to `world_bench.rs` with zero deterministic replay divergence and measured baseline table committed under `#5894`/`#6304`.

8. **Issue Title:** `id(conformance): machine-runnable 6-suite Platform Conformance Test Kit (id-platform-conformance) and cross-platform preflight diff CLI`
   - **Labels:** `app/id`, `kind/test`, `effort/l`
   - **Linked Inventory IDs:** `IDEA-TD-15`, `IDEA-0358`
   - **Dependencies:** `IDEA-TD-01`, `IDEA-TD-03`, `IDEA-TD-09`, `#12821`
   - **Acceptance Criteria:**
     - Single CLI command `id platform conformance run --target <id> --tier <0..4>` executing all 6 suites (C1 capability/CWE-22/SSRF honesty, C2 51-component ARIA/degradation, C3 specialization honesty, C4 pre-flight & `#12921`, C5 three-clock replay parity, C6 dry-run introspection).
     - `id world preflight --dry-run` and `--diff-platforms web,kitty,gemini,stdio` implemented and wired into CI for every built-in platform profile.

---

## Verified Sources & Citation Ledger

### A. Directly Inspected `developing-today/code` `main` Blobs (Pinned `0625e277cef41951ba1d3726fc46472178cf781f`)

- `pkgs/id/examples/roc-world/Ui.roc` (L1–250; 1,456 lines total)
- `pkgs/id/crates/id-core/src/world_presentation/semantic.rs` (L1–260; `ALLOWED_SEMANTIC_KINDS` 38 kinds, DoS bounds, `is_safe_semantic_url`, `text_projection`)
- `pkgs/id/crates/id-render/src/vocabulary.rs` (L1–380; `#5849` 32 elements + `conditional` + `raw`, `PRESENTATION_ATTRS`, `UNIVERSAL_ATTRS`)
- `pkgs/id/crates/id-render/src/lower_semantic.rs` (L1–920; HTML5/terminal/Gopher/Gemini lowerers + verified fallthrough at L554–566)
- `pkgs/id/crates/id-caps/src/world_caps/purity.rs` (L1–154; `PurityClass`, `ImpurityKind`, exhaustive provider map)
- `pkgs/id/crates/id-caps/src/composition_purity.rs` (L1–250; `CompositionMode::{Embed, Integrate}`, `ISOLATION_BOUNDARY_VIOLATION`)
- `pkgs/id/crates/id-caps/src/http_fetch_url.rs` (L1–104; `normalize_http_fetch_host`, `validate_http_fetch_url`, `http_fetch_entry_admits`)
- `pkgs/id/crates/id-caps/src/world_scopes.rs` (L1–212; `WorldScopes`, role presets, attenuation)
- `pkgs/id/crates/id-caps/src/{cap_class.rs,cap_diff.rs,cap_notice.rs}` (`CAP_CLASS_TABLE_VERSION = 3`, `CapDiff`, `CapNotice`, `NoticeChoice`)
- `pkgs/id/crates/id-cli/src/app_manifest.rs` (L1–260; `AppManifest`, `Platforms`, `Capabilities`, `#4203` dispositions)
- `pkgs/id/crates/id-worlds/src/kitty_graphics.rs` (L1–480; `CHUNK_CHARS`, `PayloadClass`, `GraphicsGate`, `t=d` encoder)
- `pkgs/id/crates/id-worlds/src/world_ssh/kitty.rs` (L1–250; `KITTY_PUSH`/`POP`/`QUERY`, `VerifyFilter`, `KittyPhase`)
- `pkgs/id/crates/id-bevy-presenter/src/world_host.rs` (L1–290; `EmbeddedHost`, synchronous `store.append` at L254)
- `pkgs/id/contract/shell-suite.v1.json` (L1–69; 5 registered shells)
- `pkgs/id/book/research/{clients.md,research-clients.md,roc.md,scale.md,idea-inventory.toml}` & `pkgs/id/book/design/{capabilities-providers.md,shells-surfaces.md,worlds-runtime.md,scale-hardening.md}`
- `doc/2026-11-24T02-45-34Z_design_roc-platform-composer/2026-11-24T02-45-34Z_design_roc-platform-composer.md`
- `doc/2026-11-24T03-36-48Z_design_id-feature-composition/2026-11-24T03-36-48Z_design_id-feature-composition.md` (§7–§11)
- `doc/2026-11-08_design_id5781.md`, `doc/2026-11-08_decision_id5854_per_target_composition.md`, `doc/2026-11-08_decision_id5855_rendering_pipeline_conformance.md`
- Live GitHub issues inspected via `gh issue list`/`gh issue view` (`2026-12-02`): `#18437`, `#14056`, `#12921`, `#14050`, `#15022`, `#1071`, `#12821`, `#5964`, `#12640` (verified `CLOSED`/`COMPLETED` `2026-12-02T19:29:59Z`), plus all 117 live open `app/id` issues.

### B. Directly Verified External Primary Technical Specifications & Repositories

- **Kitty Terminal Graphics Protocol:** `kovidgoyal/kitty`, `docs/graphics-protocol.rst` (verified via `gh api`: L405–467 `t=s` POSIX `shm_open` + mandatory terminal `shm_unlink`, L721–747 `U=1`/`U+10EEEE` Unicode placeholders, L1042–1182 `a=f`/`a=a`/`a=c` animation & frame composition, L1229–1264 full key table).
- **Kitty Keyboard Protocol:** `kovidgoyal/kitty`, `docs/keyboard-protocol.rst` (verified via `gh api`: L282–326 progressive enhancement bitflags `1|2|4|8|16`, `CSI > flags u`, `CSI < number u`, `CSI ? u`).
- **Synchronized Output Mode (`?2026`):** `contour-terminal/contour`, `docs/vt-extensions/synchronized-output.md` (verified via `gh api`: DECRQM `CSI ? 2026 $ p`, DECRPM `1`/`2`, `CSI ? 2026 h` / `CSI ? 2026 l`).
- **Bevy ECS Storage Model:** `bevyengine/bevy`, `crates/bevy_ecs/src/component/mod.rs` (verified via `gh api`: L763–769 `pub enum StorageType { Table, SparseSet }`).
- **`hecs` & `flecs` ECS Architectures:** `Ralith/hecs` `README.md` & `SanderMertens/flecs` `README.md` (verified via `gh api`: archetype SoA storage, entity relationships, lockless multi-core scheduling).
- **Capability-Based Rust Filesystem Confinement (`cap-std`):** `bytecodealliance/cap-std`, `README.md` (verified via `gh api`: capability-based `Dir` handles preventing CWE-22 path traversal and `/proc/self/mem` escapes) + Linux kernel header `/usr/include/linux/openat2.h` (verified directly on VM: `RESOLVE_NO_XDEV`, `RESOLVE_NO_MAGICLINKS`, `RESOLVE_NO_SYMLINKS`, `RESOLVE_BENEATH`, `RESOLVE_IN_ROOT`).
- **WebAssembly Component Model WIT Resources:** `WebAssembly/component-model`, `design/mvp/WIT.md` (verified via `gh api`: L1774–1799 `resource` handle semantics).
- **Iroh QUIC Unreliable Datagrams:** `n0-computer/iroh`, `iroh/src/endpoint/connection.rs` (verified via `gh api`: L885–1038 `open_uni`, `open_bi`, `read_datagram`, `send_datagram`, `max_datagram_size`) & **IETF RFC 9221** (_"An Unreliable Datagram Extension to QUIC"_, T. Pauly, E. Kinnear, D. Schinazi, March 2022, verified via `rfc-editor.org`).
- **Protocol Specifications:** **IETF RFC 1436** (_"The Internet Gopher Protocol"_, F. Anklesaria et al., March 1993, verified via `rfc-editor.org`), **IETF RFC 854** (_"Telnet Protocol Specification"_, J. Postel, J. Reynolds, May 1983, verified via `rfc-editor.org`), **Gemini Protocol Specification** (`https://geminiprotocol.net/docs/protocol-specification.gmi`, verified via `curl`), and Gabriel Gambetta (_"Client-Server Game Architecture"_, `https://www.gabrielgambetta.com/client-server-game-architecture.html`, verified via `curl`).

### C. Historical / Academic Bibliographic References

- Pike, R., Presotto, D., Dorward, S., Flandrena, B., Thompson, K., Trickey, H., & Winterbottom, P. (1995). _"Plan 9 from Bell Labs."_ Computing Systems, 8(3), 221–254. `[Bibliographic reference; full text not fetched on VM]`
- Bernier, Y. W. (2001). _"Latency Compensating Methods in Client/Server In-game Protocol Design and Optimization."_ Game Developers Conference (GDC) 2001. `[Bibliographic reference; full text not fetched on VM]`
- Ford, T. (2017). _"Overwatch Gameplay Architecture and Netcode."_ Game Developers Conference (GDC) 2017. `[Bibliographic reference; full text not fetched on VM]`
