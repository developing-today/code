# bookmarks

An archiving web-clipper bookmark keeper, part of the everyday utility
suite (#21554).

A bookmark is a URL with a title, tags, a note and a read flag. You can
also **clip** a page: paste its text into the bookmark, and the words stay
searchable after the page changes or goes away. `find` searches titles,
URLs, tags, notes and clipped text.

The app is pure (`purity = "pure"`, `permissions = ["graph", "graph.read"]`,
web route `/bookmarks`): it never fetches a page itself, and exposes structured
ID Graph triples alongside its Netscape export. One `core/App.roc` drives all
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
  cd apps/bookmarks/core && roc test App.roc && cd .. &&
  bash program/build.sh && bash stdio/build.sh && bash web/build.sh'
```
