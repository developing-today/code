# bookmarks

An archiving web-clipper bookmark keeper, part of the everyday utility
suite (#21554).

A bookmark is a URL with a title, tags, a note and a read flag. You can
also **clip** a page: paste its text into the bookmark, and the words stay
searchable after the page changes or goes away. `find` searches titles,
URLs, tags, notes and clipped text.

The app is pure (`id = "bookmarks"`, `name = "Bookmarks"`, `version = "0.1.0"`,
`primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`,
`[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`,
`route = "/bookmarks"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`):
it never fetches a page itself (`core/App.roc:1183-1184` emits `wants = |_model| "{}"`),
and exposes structured ID Graph triples passively in `records` and `graph export`
alongside its Netscape export. One `core/App.roc` (59 inline `expect` tests) drives all
eight platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`;
`default_surface = "semantic"`, `line_mode = true`,
`wasm_bundle = "web/bookmarks-web.wasm"`).

## Commands

| Line                                          | Effect                                                                                             |
| --------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `add <url> [title]`                           | Save a link. The title defaults to the host. A URL already saved is refused with its number.       |
| `title <n> <text>`, `note <n> <text>`         | Set the title or note (an empty note clears it). `<n>` is the number, with or without `#`.         |
| `tag <n> <tag...>`, `untag <n> <tag...>`      | Tags are 1 to 32 of `a-z 0-9 - _`, at most 16 per bookmark.                                        |
| `clip <n>`                                    | Then paste the page text, line by line. `end` saves it as the archive, `cancel` keeps the old one. |
| `open <n>`                                    | Details and archive; marks it read. `unread <n>` marks it unread again.                            |
| `list`, `list unread`, `tagged <tag>`, `tags` | Browse. Unread bookmarks show `*`, clipped ones `[archived]`.                                      |
| `find <text>`                                 | Case-insensitive search over everything, the archive included.                                     |
| `remove <n>`                                  | Delete a bookmark.                                                                                 |
| `export`                                      | A Netscape bookmark file (`<!DOCTYPE NETSCAPE-Bookmark-file-1>`) with tags and notes.              |
| `graph`, `graph export`                       | Summary counts (`GRAPH marks=<n> tags=<e>`) or raw `id.bookmarks/v1` graph triples.                |
| `import`                                      | Paste a bookmark file. `end` or `</DL>` finishes, `cancel` stops.                                  |
| `play` / `challenge`                          | Start (or restart) the arcade challenge below. `challenge off` leaves it, like `quit`.             |
| `answer <text>` / `guess <text>`              | Answer the current challenge round.                                                                |
| `hint`                                        | Challenge clue, -25 points once per round (asking again is free).                                  |
| `next`                                        | Advance after a resolved challenge round.                                                          |
| `quit`                                        | Leave the challenge and return to the plain keeper.                                                |

## Arcade challenge: Bookmark Recall

`play` (or `challenge`) starts a six-round campaign over the keeper's own
rules, seeded in the app so every surface plays the same game and your own
bookmarks are never touched — tool commands keep working between rounds.
The rounds escalate: the default title of a saved link, URL normalization,
which schemes are refused, how tags are stored, the duplicate-save reply,
and the first line of the Netscape export.

Each round allows 3 tries, scoring 100/60/30 points, with a flat +10
streak bonus from the second consecutive correct round on. `hint` costs
25 points once per round. A failed round costs one of 3 lives; the view
flags `DANGER` on the last try of a round and on the last life. Finish
round 6 at or over the 400-point goal to win (grades: S ≥ 600, A ≥ 500,
B ≥ 450, C ≥ 400, otherwise D); running out of lives, or finishing below
the goal, loses. Answers are judged case-insensitively with whitespace
and commas collapsed. `next` advances after a resolved round, `quit`
(or `challenge off`) leaves, and `play` after a win/lose banner starts
again. While clipping or importing, typed lines are paste text, so
challenge commands only work outside those modes; `reset`/`clear` leave
the challenge with everything else.

Both views carry the button row `[Play] [Answer] [Hint] [Next] [Quit]`;
during a challenge they also show the goal/score/round/streak/lives/tries
status line and the current round prompt. The challenge state rides in
the snapshot only while a challenge is on, so a keeper-only snapshot is
byte-identical to the legacy form and legacy snapshots restore with the
challenge off.

## ID Graph

- Permissions: `app.toml` declares `permissions = ["graph", "graph.read"]` alongside `purity = "pure"`, while `core/App.roc:1183-1184` emits `wants = |_model| "{}"` (zero runtime capability requests/subscriptions; graph triples are exposed passively via `records` and `graph export`).
- `graph export` emits newline-delimited `id.bookmarks/v1` triples (`subject<TAB>predicate<TAB>json_object`) under subject `id.bookmarks/v1:mark:<id>` with predicates `type`, `id`, `url`, `title`, `read`, `archived`, optional `note`, and one `tagged` triple per tag. Empty collections return `GRAPH_EXPORT empty`.
- Page archive bodies are omitted from graph records to keep exports concise and bounded.
- `records(model)` includes the same triple stream under the non-breaking `"graph_records"` JSON field (empty string when no bookmarks exist).

## URL rules

- Only `http`, `https`, `gemini` and `gopher` URLs are kept. A
  `javascript:`, `data:` or other link is refused, typed or imported, so
  a bookmark can never run code.
- The scheme and host are lowercased, the `#fragment` is dropped, and an
  empty path becomes `/`, so the same page is never saved twice.
- URLs with spaces, quotes, angle brackets, control bytes or a user name
  (`user@host`) are refused.

## Limits

1,000 bookmarks; URLs up to 2,048 bytes; titles and notes up to 300
bytes; a clip up to 400 lines and 32 KiB; an import up to 4,000 lines.
Restoring a snapshot re-checks every bookmark the same way.

## Build and test

```sh
nix develop ./pkgs/id --command bash -c '
  roc test pkgs/id/apps/bookmarks/core/main.roc &&
  bash pkgs/id/apps/bookmarks/program/build.sh &&
  bash pkgs/id/apps/bookmarks/stdio/build.sh &&
  bash pkgs/id/apps/bookmarks/web/build.sh
'
```

The build scripts emit `program/bookmarks.wasm`, `web/bookmarks-web.wasm`, and `stdio/bookmarks-stdio`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, 8-field record at `core/App.roc:123-133`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:135-144`) targeting the native `x64musl` 3-callback stdio
  platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `core/App.roc:1183-1184` unconditionally returns
  `"{}"` (zero live subscriptions or capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol));
  note the manifest-vs-code discrepancy that `app.toml` declares
  `purity = "pure"` alongside `permissions = ["graph", "graph.read"]` even
  though the guest emits no runtime `graph` requests (59 inline `expect`
  checks in `core/App.roc`).

## Manifest Drift Audit

Audited at base `4c92801bac0e77dbef0873ed23f77ad694a6666b` (run `20270101-221528z`, model `Gemini`, `2027-01-01T22:15:28Z` / `2027-01-01T16:15:28-06:00`, seed `Gemini|2027-01-01T22:15:28Z|2027-01-01T16:15:28-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "bookmarks"`, `name = "Bookmarks"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/bookmarks"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/bookmarks-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = ["graph", "graph.read"]`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 1184-1184); **59** inline `expect` blocks.
- **Drift Result:** **Discrepancy flagged:** `app.toml` declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`, while `core/App.roc` emits `wants = |_model| "{}"` (zero runtime capability requests/subscriptions; graph triples are exposed passively via `records` and `graph export`). See `EXPOSITION.md` and `PROPOSED_ISSUES.md`.
