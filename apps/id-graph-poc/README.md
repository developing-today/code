# id-graph-poc: PoC 1 (Rummager-like organising)

Slices 1–2 of #14037. Slice 1 is built on the D3 record
(`doc/2026-11-24_design_id-graph-layer-typed-links-verbs/D3-graph-layer.md`).
Slice 2 is a fixture-backed live-transclusion host renderer using the D2
record (`doc/2026-11-25T01-40-00Z_design_id-apps_d2_transclusion/`).

Slice 3a starts the live core app (`core_app.py`): both halves on one local
graph, displayed through D5 and carried through D4.

Run the done checks from the repo root:

    python3 -I apps/id-graph-poc/check.py
    python3 -I apps/id-graph-poc/check_transclusion.py
    python3 -I apps/id-graph-poc/check_core_app.py
    python3 -I apps/id-graph-poc/check_terminal.py
    python3 -I apps/id-graph-poc/check_web_app.py   # needs node on PATH
    python3 -I apps/id-graph-poc/check_organise_panel.py   # needs node on PATH
    python3 -I apps/id-graph-poc/check_probe.py

## What it shows

- A curator (`ed25519:dddd4444curator`) who authored none of the D3 fixture
  objects collects them into `coll-meetup-2026-11-22` with `collect` links.
- Discovery over verb links: backlinks (`what links here`), neighbourhood
  (`what is this near`), and recent changes.

## Model gap: `collect` is provisional

D3 v1 has no collection kind and no `collect` verb. This PoC admits `collect`
provisionally so that organising has a link to carry it. It is not an
admission under D3 §5: it has no create/traverse rule, rendering hint, or
second implementation yet. Per the build-on-system principle the gap is
recorded for D3 (#13885) to decide, not patched app-locally. PoC 2 and the
live app are out of scope for slice 1.

## Slice 3a: the core app on one graph

`core_app.py` is one local graph that the app writes to and saves as a JSON
file. It holds D5's Zettelkasten/reply-thread case: a note, replies to it from
a chat message and a forum post, a reply to the chat message, and a private
reply only its author can read. A curator who wrote none of it collects the
note and the forum post, and composes a page that embeds the note live.

- **Organising:** a collection is an object and membership is a D3 `nest`
  link by the curator, the shape D2 and D5 already use for collections.
  Discovery is backlinks over D5's view and recent changes.
- **Composition:** a page embeds objects with D2 live embeds. Editing the
  note changes the page without recomposing it; a wrong-author supersede is
  ignored; an embed the viewer cannot read says only `unavailable`.
- **Display:** every view is a D5 frame from `view_reference.py`, shown as the
  list/tree floor or as a static web page (`core_app.py html PATH`) whose
  node positions come from `web_reference.py`.
- **Carrying:** `export_bundle` writes what one viewer sees around a focus as
  a signed D4 bundle with `bundle_reference.py`; `import_bundle` verifies it
  with D4's reader and adds it to another local graph, where the thread
  renders the same. Private objects and forged edits are not carried.

The app calls the designs' reference code rather than re-implementing it.

Gaps found, for the owning designs:

- **D4:** neither reference reader returns the verified objects, so the app
  slices them out after `read_a` passes. A reader that yields verified
  payloads belongs in D4.
- **D4:** a bundle carries objects, not area membership, so the receiver
  must already know each object's area; an unknown area is refused. Read
  access across graphs is D4 grants (slice 2), not wired here.
- **D3/D4:** objects are carried as D5-shaped JSON with short ids, not D3
  canonical objects addressed by digest.
- **D2/D5:** D2 embeds an object or a collection, not a thread. The page
  shows an embedded note's thread as a D5 reply frame around it.
- **Hosting:** local-only, as PoC 2 decided. The web view is a static page;
  WASM is a later slice; slice 3c adds the interactive renderer.

## Slice 3b: the terminal renderer

`terminal.py` draws the same thread in a terminal, on the surface D5 slice 3
(`slice-3-kitty.md`) picks from what the terminal confirmed:

- **No terminal** (a pipe, or no probe answered): the floor as plain lines,
  with no escape bytes.
- **A terminal without confirmed Kitty graphics** (tmux without passthrough,
  a refused PNG query, no synchronized output, unknown cell size): the floor
  on the alternate screen, with D5's named fallback reason.
- **Kitty graphics confirmed:** one PNG at the pane's pixel size, drawn here
  on D5's web projection, placed under the text, with labels in the cells
  beside each dot. A mouse report goes through D5's SGR parser and hit test
  on the same points, so a click names the node under it.

Labels are sanitised with D5 slice 4's rule, so a title carrying escape
sequences or bidi controls reaches the terminal as plain text. Every mode the
renderer turns on is turned off by `teardown`, and the picture is freed.

    python3 -I apps/id-graph-poc/terminal.py --profile kitty

The profile names are D5 slice 3's. A profile stands in for the terminal's
answers; without one, the renderer probes the terminal (slice 3d below), and a
pipe always gets lines. Live hover overlays and focus transitions are later
slices.

With `--server` the terminal draws a real graph instead of the demo one: it
asks a running id-web for `POST /api/d5/frame`, the same frame the
`/apps/graph` page draws, and renders it on the same surfaces.

    python3 -I apps/id-graph-poc/terminal.py --server http://127.0.0.1:3000 --focus note-1 --viewer ana

Only http and https servers are asked, redirects are not followed, and a
refusal is printed with the server's own code (for example
`focus_unavailable`). Labels are sanitised again on this side.

## Slice 3c: the interactive web renderer

`web_app.py out.html` writes one self-contained page. It walks the frames a
viewer can reach from the focus (breadth first, at most 32), embeds them as
JSON with `<`, `>` and `&` escaped, and inlines `d5_graph_renderer.js`
(kept in id-web, which serves the same renderer live at `/apps/graph`).

`d5_graph_renderer.js` ports D5's `project`, `hit`, keyboard order and floor lines
from `web_reference.py` and `view_reference.py` and draws SVG with
`textContent` only. Click opens a node or inspects a link, double click or
`f` refocuses, arrow keys move through D5's keyboard order and announce in a
live region, and Enter opens. Refocusing on a node whose frame was not
reached says `not loaded` rather than guessing.

`check_web_app.py` runs the renderer under Node with a fake DOM whose HTML
setters throw, and checks it against the Python references: projection to
1e-9, hit testing at node centres, edge midpoints and random points (beside a
threshold), keyboard order and floor lines, on the demo thread and on D5's
400-node synthetic graph. It also checks that hostile titles stay text, that
the page carries nothing the viewer cannot read, the frame cap, and a gesture
script. Live terminal probes and use from the ID apps surface remain.

## The organising panel on the live page

id-web's `/apps/graph` page now carries the Rummager half under the graph.
`d5_graph_organise.js` follows the renderer's selection (falling back to the
focus) and, as the page's viewer, shows what links to it
(`/api/core-graph/backlinks`) and what changed (`/api/core-graph/changes`,
paged from its cursor). Its controls add the selection to a collection,
start a collection holding it, and hang a kept typed link off it. "Start
collection" posts `create_only`, so it is refused with `id_taken` rather
than replacing a collection or an object. A refusal is said in words and
leaves the page as it was; a change redraws from a fresh frame and keeps
the selection when the frame still holds it.

Under "Composed view" the panel reads the selection composed live
(`/api/core-graph/compose`): an object's own words with each inner embed
drawn in one level deep, a live embed at its target's current body and a
snapshot embed at its pin, or a collection's members. An embed the viewer
may not read is one bare line that names nothing about it, and an
unreadable object answers exactly as a missing one. "Check for changes"
reads the composed view again, so an edit elsewhere shows up there.

Under "Carry", "Export as bundle" asks `/api/d5/export` for a signed D4
bundle of what the viewer sees around the selection and puts it in the
text box to copy. "Import bundle" posts the box to `/api/d5/import` as the
viewer, which takes it in as their own private copies, says what was
imported and left as it was, and redraws.

`check_organise_panel.py` mounts the renderer and the panel under Node on a
fake DOM over a scripted API, and checks what each control posts, the
refusals, the redraw and that API text reaches the page only as text.

## Slice 3d: probing the live terminal

`probe.py` asks the terminal for D5 slice 3's facts in one write with one
250 ms deadline: the Kitty graphics query (id 31), the PNG query (id 41),
DECRQM for synchronized output and the three mouse modes, and the cell size
(`CSI 16 t`). Primary device attributes go last, so their reply ends the probe
early. The grammar follows the shared #786 detector in
`pkgs/id/crates/id-worlds/src/world_terminal.rs`: only complete matching
replies count, two different answers to one query void every claim, and every
other byte goes back as typed input, in order. Nothing is written to a pipe.

`terminal.py` with no `--profile` now probes and draws on the surface the
answers allow. `check_probe.py` checks every D5 slice 3 profile against a
scripted terminal, interleaved keys, byte-at-a-time arrival, malformed,
partial, late and conflicting replies, and runs `terminal.py` on a real
pseudo-terminal that answers like Kitty, answers nothing, or has Enter typed
during the probe.

The shared Rust detector now asks the same cell size and three mouse modes
in its one burst, so `TerminalProfile` carries `mouse_sgr`,
`mouse_any_event`, `mouse_pixels` and `cell_pixels` too. They do not change
the presentation tier.

## Automation & Schedule Registry

Recurring repository automation and CI validation schedules—including
`.github/workflows/id-check.yml` (`41 8 * * *`, daily 08:41 UTC) and
`.github/workflows/nix-ci.yml` (`17 8 * * *`, daily 08:17 UTC)—are tracked in
the central [Fleet Schedule Registry](../../doc/fleet-schedule-registry.md).
