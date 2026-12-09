# Design: compound-part lifecycle, focus negotiation, crash containment and closure export (#21484)

## Request

Issue #21484 (IDEA-0547, from the track-A prior-art research in
`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`)
asks for a formal compound-part lifecycle for `id-layout` and
`CompositionMode::{Embed, Integrate}`:

1. in-place focus, shortcut and command-palette negotiation between a host
   and the parts it embeds;
2. crash-contained slot recovery: a failed child restarts without disturbing
   its siblings or the host's purity;
3. Bento-like export of a whole compound (its layout graph, parts and blobs)
   into a portable `IDBUNDLE` and a standalone HTML file.

OpenDoc is the cautionary precedent: parts shared one address space, so one
part's crash took the document down. Bento's strength was the other half:
a compound document travelled as one self-describing container.

## What exists today

Read on main at 2026-12-09T22:00Z.

- **Layout tree.** `id_core::layout` (the Rust mirror of
  `packages/id-layout/Layout.roc`) holds `LayoutNode::{Leaf, Split, Grid,
SidePanel, Tabs}`. A leaf is `LeafData { slot_id, app_id, session_id,
title, min_w, min_h, mode: EmbedMode }`; `solve` turns a tree into
  `ResolvedSlot`s and `encode`/`decode` give it a checked JSON form.
  `SessionStatus` is `Foreground | Background | Detached | Destroyed`.
- **Composition purity.** `id_caps::composition_purity` defines `Embed`
  (the host holds only opaque `{slot_id, session_id, app_id, rect}` handles,
  and a direct call across the boundary fails with
  `isolation_boundary_violation`) and `Integrate` (capabilities upsert into
  one profile).
- **TUI host.** `id_tui_shell::world_mux::WorldPaneMux` keeps each pane's
  `WorldLease` across layout, page and breakpoint changes and asserts
  `restart_count == 0`. Keys go to the shell or, with
  `InputTarget::ChildPane(sid)`, to the focused pane until `Ctrl-G`.
  - A view fault is already contained: `refresh_visible_panes` records it
    on that pane's `last_error` and keeps refreshing siblings.
  - An input fault is not: `send_input` returns the world's error with `?`,
    and it propagates out of `handle_key_async`, so one broken pane turns a
    keypress into a host error.
  - Nothing restarts a pane; `restart_count` is only ever 0.
- **Web host.** `<roc-wasm-app>` in `examples/roc-web-wasm/web/embed.mjs`
  has the states `idle | loading | ready | background | error | destroyed`.
  A mount failure shows the element's own error box, so one element's
  failure stays in its Shadow DOM. But in `embed` mode `#onKeydown` calls
  `preventDefault` and `stopPropagation` on every key it can encode, so a
  focused embedded part swallows the host's shortcuts and there is no
  escape key. `integrate` mode lets events bubble (`composed: true`).
- **Export formats.** `id_core::idbundle` packs `IDBUNDLE/1`: BLAKE3 digest
  per entry plus a manifest digest, verified before any import writes.
  `id_web::presentation::single_file` already builds a single-file HTML
  page (scripts and styles inlined, other assets as `data:` URLs, extra
  pages as `<template data-page>`).
- **Command sources.** Every app's semantic surface already lists its
  actions (`Ui.doc(title, root, [Ui.action(id, command, label), ...])`).

## Design

### 1. Part lifecycle

One state machine per slot, the same on every host:

```
Mounting ──ok──▶ Live(Foreground | Background) ──detach──▶ Detached
   │                  │      ▲                                 │
   │                fault    └──────── restart ok ─────────┐   │
   ▼                  ▼                                     │   ▼
 Faulted ◀──fault── Restarting ◀── restart (budget left) ── Faulted ──close──▶ Destroyed
```

- `SessionStatus` gains `Faulted`. A faulted part keeps its slot, its rect
  and its lease; it renders a fixed placeholder (title, fault reason,
  attempts used, a `Restart` action) drawn by the host, never by the part.
- Introspection: a faulted session appears at the same tier as it would if
  live (Tier 1 on its page, Tier 2 across pages), with `status: "faulted"`
  and no fault text. The fault text is Tier 0 (the part itself, and the
  host's own placeholder).
- `restart_count` keeps its current meaning: layout, page and breakpoint
  changes never restart a part. It now counts fault restarts only, so the
  existing invariant tests keep passing unchanged.

### 2. Crash containment

A fault is any error from the part's world on `input`, `view_at` or a
scheduled delivery, a trap in the WASM guest, or a surface that fails to
parse twice in a row.

- **Contained.** The host catches the fault where it happens, moves that
  slot to `Faulted`, and returns normally. In the TUI this means
  `send_input_bytes` no longer propagates a world error with `?`: it
  records it and returns `Ok`, matching what `refresh_visible_panes` does
  today. On the web, `sendInput` and the tick timers catch per element.
- **Siblings untouched.** No other slot's state, focus, lease or tick
  changes. If the faulted slot had focus, focus stays on it (so the user
  sees the placeholder and its `Restart` action) but input routing falls
  back to the host until the part is live again.
- **Host purity.** Recovery uses only the opaque handle the host already
  holds. An `Embed` host never reads the part's model to recover it.
- **Restart.** Restart reopens the part's world by name through
  `WorldHub`, which rebuilds state from its journal (the same path idle
  eviction already uses), then remounts the slot. The event that faulted is
  not replayed into the new instance unless the journal recorded it.
- **Budget.** Three automatic restarts per slot, spaced by the host's own
  step counter (1, 4 and 16 host ticks), never by wall-clock time, so the
  behaviour is deterministic in tests. After the budget the slot stays
  `Faulted` until the user presses `Restart`, which grants one more attempt.
- **Integrate groups.** Parts composed with `Integrate` share one profile
  and may call each other, so they fault and restart as one group. That is
  the honest price of integration; it is why `Embed` is the default.

### 3. Focus, shortcut and command-palette negotiation

Keys resolve in a fixed order, and both hosts implement the same order:

1. **Host-reserved chords** always go to the host and are never delivered
   to a part. The set is small and fixed: `Ctrl-G` (leave the part, as the
   TUI does today), `Ctrl-K` (command palette) and `Ctrl-Tab` /
   `Ctrl-Shift-Tab` (next and previous slot).
2. **Claims of the focused part.** A part lists the chords it needs in its
   manifest:

   ```toml
   [input]
   claims = ["ctrl+s", "ctrl+z", "f2"]
   ```

   A claim may not name a host-reserved chord; the manifest check rejects
   it. Plain printable keys, arrows, `Enter`, `Tab` and `Esc` always go to
   the focused part, so no app has to claim them.

3. **Everything else** goes to the host's own shortcut map. If the host has
   no binding, the key is dropped.

On the web this replaces the blanket `preventDefault` +
`stopPropagation` in `#onKeydown` with "consume only what steps 1–2 give to
the part". `Integrate` parts use the same order, except that unclaimed keys
also bubble to the integrated container before the host.

Focus moves only on a user act (click, `Ctrl-Tab`, the palette) or when the
focused slot is destroyed. A part cannot take focus by itself, so an
embedded part cannot steal input from the user.

The **command palette** (`Ctrl-K`) lists the host's commands, then the
focused part's actions from its last semantic surface (`Ui.action` ids and
labels). Choosing a part action sends its command line to that part, the
same as clicking the action button. The palette shows only the focused
part's actions: an `Embed` host never shows one part's actions inside
another, and actions are taken from the surface the part already published,
so the host reads nothing new across the boundary.

### 4. Closure export

A compound is one `LayoutNode` page tree plus the parts in its leaves. It
exports as an `IDBUNDLE/1` with these entries:

| Entry                           | Content                                                |
| ------------------------------- | ------------------------------------------------------ |
| `compound/layout.json`          | `layout::encode` of the page tree                      |
| `compound/parts.json`           | per slot: `app_id`, module digest, mode, title, status |
| `modules/<blake3>.wasm`         | each distinct app module once, named by its digest     |
| `parts/<slot_id>/app.toml`      | the part's manifest                                    |
| `parts/<slot_id>/snapshot.json` | the part's `snapshot` at export time                   |
| `blobs/<blake3>`                | blobs the snapshots name, once each                    |

- The bundle's metadata carries `kind = "compound/v1"`, so an importer can
  tell it from other bundles before reading entries.
- `IdBundleV1::verify` runs before anything is written, as it does today.
  Import then restores each part from its snapshot into a new session and
  mounts the tree; a part whose module or snapshot fails to restore is
  imported as `Faulted` with the reason, and its siblings still import.
- **What leaves the device.** Only parts whose snapshot is their own data
  are exported in full. A part holding impure capabilities exports its
  manifest and a placeholder, not its snapshot, and the import shows it as
  "needs reconnecting" unless the user opts it in at export time. A faulted
  part exports its last good snapshot or none.
- **Standalone HTML.** The same closure feeds
  `id_web::presentation::single_file`: the web runtime and each module are
  inlined as `data:` URLs, the layout and snapshots as JSON in the page,
  and each extra page as a `<template data-page>`. The file opens offline
  and runs every pure part; impure parts show their placeholder.

## Slices

1. **TUI containment.** Add `SessionStatus::Faulted`, stop
   `send_input_bytes` from propagating world errors, add the placeholder
   and restart budget in `WorldPaneMux`. Tests below, items 1–3.
2. **Web containment and keys.** Per-element fault handling in
   `embed.mjs`, the resolution order above, and the `[input] claims`
   manifest check. Tests items 4–5.
3. **Command palette** on both hosts. Test item 6.
4. **Compound export and import** to `IDBUNDLE/1`. Tests items 7–8.
5. **Standalone HTML** from the same closure. Test item 9.

Each slice is its own PR; slice 1 needs no format change and can land
first.

## Verified when

1. A `WorldPaneMux` test mounts two panes, makes one world fail on input,
   sends a key to it, and gets `Ok` from `handle_key_async`; the failing
   pane is `Faulted`, the sibling's `last_sequence` and view are unchanged,
   and a key routed to the sibling still advances it.
2. The same test restarts the faulted pane through the budget (1, 4, 16
   ticks), then shows it stays `Faulted` until an explicit restart.
3. The existing `restart_count == 0` tests across preset, page and
   breakpoint changes still pass.
4. An `embed.mjs` test shows `Ctrl-G` and `Ctrl-K` reach the host while an
   embedded part is focused, a claimed chord reaches the part, and an
   unclaimed `Ctrl` chord does not.
5. A manifest that claims a host-reserved chord is rejected with a named
   error.
6. The palette lists exactly the host commands and the focused part's
   `Ui.action`s, and choosing one sends that part its command.
7. Export then import of a two-part compound gives the same
   `layout::encode` output and the same per-part `snapshot`.
8. Flipping one byte in any entry makes import fail before any session is
   created (the existing `verify` guarantee), and a bundle with one
   unrestorable part imports with that part `Faulted` and the other live.
9. The standalone HTML for a pure two-part compound renders both parts
   with networking disabled.
