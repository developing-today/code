# pastebin

A content-addressed pastebin, part of the everyday utility suite (#21554).

A paste is named by the **SHA-256 of its text**, so the same text always
has the same id on every device, and any stored paste can be checked
against its own name. Titles are labels beside the text and are not part
of the name. Pasting text that is already stored adds nothing and answers
with the existing id.

Several participants can share one board. Each has their own draft while
typing, and only the author of a paste can retitle or delete it.

The app is pure (L1, `permissions = []`): it asks the host for nothing.
One `core/App.roc` drives all eight declared platforms (`roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`; `default_surface = "semantic"` via `Ui.render_json`). SHA-256 is implemented in
Roc and checked against the FIPS 180-2 vectors.

## Commands

| Line                  | Effect                                                                                                                                                                                                                   |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `paste [title]`       | Start a paste. Every following line is text until a line holding only `.`, which saves it; `.cancel` throws the draft away. A line starting with `..` loses one dot, so `..` stores a lone `.`. Leading spaces are kept. |
| `show <id>`           | The paste with its full `sha256:` name, size and author.                                                                                                                                                                 |
| `raw <id>`            | The text alone.                                                                                                                                                                                                          |
| `list`, `find <text>` | Every paste, or those whose title or text contains the words (case-insensitive).                                                                                                                                         |
| `verify <id>`         | Hash the stored text again and compare it with its name.                                                                                                                                                                 |
| `title <id> <text>`   | Retitle your own paste; empty text removes the title.                                                                                                                                                                    |
| `delete <id>`         | Delete your own paste.                                                                                                                                                                                                   |

An id is at least 4 leading hex digits of the hash, with or without
`sha256:` in front, as long as it picks out one paste. Lists show the
first 12.

## Limits

A paste holds at most 400 lines and 32768 bytes; a board holds at most
200 pastes and 256 KiB of text. A paste over a limit is refused whole.

## State

`snapshot` writes the pastes and any open drafts as JSON. `restore`
hashes every paste again and keeps only those whose text still matches
their name, within the same limits, so an edited snapshot cannot bring
in a paste under a false id.
