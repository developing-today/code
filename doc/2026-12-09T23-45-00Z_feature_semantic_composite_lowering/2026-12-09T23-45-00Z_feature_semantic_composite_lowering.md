# Lowering the semantic/1 composite kinds (#21535)

## Intent

Ten `semantic/1` kinds from #5849 had no lowering arm and fell through
to a generic `<section data-kind>` in HTML (and to plain blocks in the
terminal, Gopher and Gemini lowerers): `dialog`, `menu`, `menu-item`,
`toolbar`, `sidebar`, `tabs`, `tab`, `master-detail`, `detail` and
`preference`. A Roc app that used them got markup with no semantics: a
menu whose items could not be pressed, a preference with no control.
The issue also asks to unify the #5849 compile-time registry
(`id-render/src/vocabulary.rs`) with the wire vocabulary
(`ALLOWED_SEMANTIC_KINDS` in `id-core`) as one data table.

## Plan

1. HTML lowering for the ten kinds, script-free (this slice).
2. Terminal lowering: box-drawn dialog and sidebar, numbered menu items
   and tabs, preference prompts.
3. Gopher and Gemini lowering: menu items and tabs as links,
   preferences as input prompts.
4. One data-driven table that both `vocabulary.rs` and the wire
   allowlist read, with a test that they cannot drift.

## 2026-12-09T23-45-00Z Progress: slice 1, HTML

`id-render/src/lower_semantic/composite.rs` lowers the ten kinds:

- `dialog`: an open, non-modal `<dialog>` labelled by its title. Its
  `show` slot gates it: false (`false`, `0`, `no`, `off` or empty) means
  it is not rendered, per #5849 §8. Other elements still ignore `show`;
  applying it universally is a separate change.
- `menu`: a `<menu>` inside a form that posts to the document's action
  route; each `menu-item` is a submit button carrying its action, and
  `disabled-when` true disables it.
- `toolbar`: `role="toolbar"` with its title as the label.
- `sidebar`: `<aside>` with its title as the label and heading.
- `tabs`: in-page links to every `tab` panel, then the panels, all
  visible without script.
- `master-detail` and `detail`: labelled regions.
- `preference`: a labelled native control named by `bind`: checkbox
  (toggle), select (choice, options from `item` children or a
  comma-separated `options`), number input with `min`/`max`, text input
  with `minlength`/`maxlength`. Constraint values that do not parse as
  numbers are dropped rather than echoed.

## 2026-12-10T00-20-00Z Progress: slice 2, terminal

Folded into the same PR. The terminal lowerer now gives the ten kinds
their own forms: a box-drawn dialog (ASCII `+= Title =+` in plain mode)
gated by `show`, menu items as `< Label >` buttons marked `(disabled)`,
a numbered tab index followed by each numbered panel, a `[ Title ]`
toolbar, a marked sidebar, and each preference as one prompt line
(`[x] Dark mode`, `Lang: [fr] (en | fr)`, `Size: [12] (8 to 16)`).
Plain mode still emits no escape bytes. Both lowerers dispatch on the
one `COMPOSITE_KINDS` list. Gopher, Gemini and the vocabulary
unification remain.

## 2026-12-10T14:30:00Z Progress: slice 3 (Gopher and Gemini)

New module `lower_semantic/composite_line.rs`, dispatched from `lower_gopher_node` and
`lower_gemini_node` on `COMPOSITE_KINDS`, as the HTML and terminal lowerers already are.

- Each kind keeps the shape of its terminal form (`+= T =+`, `== T ==`, `[ T ]`, numbered tabs).
- `menu-item` links to `<base>/action/<name>`, the route the document's own actions use; a
  disabled item or one with no action is plain text.
- `preference` prints its one-line state (shared with the terminal form), then a Gopher type `7`
  item or a Gemini input prompt on `<base>/input/<bind>`, the route `field` already uses. The Gemini
  prompt is registered in `input_prompts`, so a bare request to the route answers with status 10
  and that line as the prompt. A disabled preference offers no prompt.
- A `dialog` with a false `show` slot is not rendered.

Remaining: slice 4, one vocabulary table shared by the four lowerers with a drift test.

## 2026-12-10T19:45:00Z Progress: slice 4 (one 39-element vocabulary)

- `id-core`'s wire list gains `settings`, which `Ui.settings` already emitted and
  the validator rejected. The wire list is now the 39 elements.
- `id-render`'s source registry gains the seven wire elements (`code`, `pre`,
  `divider`, `panel`, `split`, `status-bar`, `embed-slot`) as data rows, with the
  attributes `Ui.roc` emits. Web element rows map six of them to the tags the
  semantic HTML lowering already emits; `embed-slot` keeps the layer default.
- `<text>` may now hold inline `<code>`.
- The semantic HTML lowering read `split`'s direction from `direction`, but the
  wire attribute is `dir`, so a vertical split rendered horizontally. It now reads
  `dir` (still accepting `direction`) and stacks a vertical split.
- `id-platform-html/tests/vocabulary.rs` fails when the two lists drift, and
  lowers one instance of every element on HTML, terminal (no escape bytes in plain
  mode), Gopher and Gemini.
