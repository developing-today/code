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
it never fetches a page itself (`core/App.roc` emits `wants = |_model| "{}"`),
and exposes structured ID Graph triples passively in `records` and `graph export`
alongside its Netscape export. One `core/App.roc` (58 inline `expect` tests) drives all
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
| `challenge`, `challenge off`                  | Start (or leave) the arcade quiz below.                                                            |
| `answer <1-4 or text>`, bare `1`-`4`         | Answer the live challenge round, by number or exact choice text.                                   |
| `hint`                                        | A hint for the live round, −25 points, once per round.                                             |
| `next`                                        | After a finished challenge: a harder level after a win, a retry after a loss.                      |

## Challenge mode

`challenge` starts a 6-round multiple-choice (1–4) arcade quiz on the
rules in this README, escalating round by round: which scheme is
refused, what a normalized URL looks like (fragment dropped, scheme/host
lowercased, empty path as `/`), duplicate detection, tag rules, what
`find` searches (clipped archive included), and the Netscape export
format. Level 2 and up ask harder variants of the same six rounds
(kept-vs-refused URLs, query preservation, query-distinct duplicates,
tag lowercasing/de-duplication, case-insensitive archive search, where
tags/notes land in the export).

You have 3 lives — a wrong answer costs one and moves to the next
round, the last life is flagged `DANGER last life!`, and running out
loses at once. A correct answer scores 100 + 25 per round past the
first + 25 per current streak (a perfect run scores 1350). Finishing
all 6 rounds alive is a `WIN` only at or over the goal (700 at level 1,
+150 per level, capped at 1200), otherwise a `LOSE`; either way the
result carries a grade (S/A/B/C/D/F). `hint` costs 25 points (the
score never drops below 0), once per round. `next` is only for a
finished challenge — a harder level after a win, a retry of the same
level after a loss — and `challenge off` leaves the game. Ordinary
bookmark commands keep working, and keep the game, while it is live;
the view shows a `[Challenge] [Hint] [Next] [Help]` button row.

The whole game state is one encoded string in the model's `game` field
(`""` when idle). Snapshots include it, restore re-validates it, and a
legacy snapshot with no `game` field restores idle.

## ID Graph

- Permissions: `["graph", "graph.read"]` (`purity = "pure"`).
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
cd pkgs/id && nix develop . --command bash -c '
  roc test apps/bookmarks/core/main.roc &&
  bash apps/bookmarks/program/build.sh && bash apps/bookmarks/stdio/build.sh && bash apps/bookmarks/web/build.sh'
```
