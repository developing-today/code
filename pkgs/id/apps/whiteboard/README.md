# Whiteboard (whiteboard)

A shared board of sticky notes, frames and labelled links for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, part of the everyday utility suite (#23164).

The app is pure: it reads no clock and no random source.

## How the board works

- Each participant places notes and frames, links two of them, and moves, edits, recolours or deletes them. The host's participant id is the author.
- A participant can lock an element. While it is locked, only they can change it, and only they can unlock it. Anyone can still put a dot on it.
- Each participant has five dots to vote with, one per element. Voting again on the same element takes the dot back. The view names the element with the most dots.
- Deleting a note or frame also deletes the links that end at it and the dots on it.
- Cursors are presence only. They are shared live but never enter the log.

## Merging replicas

Every change is an operation stamped with a Lamport clock and its author's id, and an element's id is that stamp, such as `4.2`. The board is the operation log replayed in clock-then-author order.

A replica takes another's operations with `ingest <clock> <author> <operation>`, in any order and any number of times. Only the ten board operations, at most 200 bytes each, are taken. A repeated operation is skipped, so every replica that has the same operations shows the same board. An operation that an earlier-ordered one makes invalid, such as an edit of a note that was deleted first, stays in the log and is skipped on every replica alike.

Records carry the whole log, so a peer can ingest it. A restore replays the log from the snapshot, drops malformed and repeated entries, and keeps at most 500 operations.

## Arcade challenge

`challenge` starts a local six-round multiple-choice quiz over the board rules — dots per participant, lock ownership, the delete cascade, Lamport ingest dedupe and ordering, cursors staying out of the log, and the colour/coordinate/size limits — worth 100, 125, 150, 175, 200 and 250 points as the rounds escalate. Answer with `answer <1-4>` or a bare `1`–`4` while a round is live. A correct answer also banks 25 points per streak link already held; a wrong answer costs one of three lives (the view warns `DANGER` at one life) and breaks the streak, and either way the round advances. `hint` costs 25 points, once per round. Finishing all six rounds with a life spare and at least the 700-point goal is a WIN, graded S/A/B/C by score; running out of lives or finishing under the goal is a LOSE (grade D). `next` deals a fresh challenge only once the current one is finished, and `challenge off` closes it at any time.

The challenge is local state only, like a cursor: it never enters the operation log, records or ingest, and answering never ticks the clock or touches the board. It rides in snapshots as one `game` string (`""` when idle); a legacy snapshot without that field restores with no challenge running.

## Commands

| Command                                  | Effect                                      |
| ---------------------------------------- | ------------------------------------------- |
| `note <x> <y> <color> <text>`            | Place a note                                |
| `frame <x> <y> <w> <h> <title>`          | Place a frame, 1 to 2000 units on each side |
| `link <from> <to> [label]`               | Link two notes or frames                    |
| `move <id> <x> <y>`                      | Move a note or frame                        |
| `edit <id> <text>`, `color <id> <color>` | Change the text or colour                   |
| `delete <id>`                            | Delete an element, its links and its dots   |
| `lock <id>`, `unlock <id>`               | Hold or release an element                  |
| `vote <id>`                              | Put a dot on an element, or take it back    |
| `cursor <x> <y>`                         | Share where you are pointing                |
| `ingest <clock> <author> <operation>`    | Take an operation from another replica      |
| `challenge` / `challenge off`            | Start or close the arcade quiz              |
| `answer <1-4>` (or bare `1`–`4`)         | Answer the live challenge round             |
| `hint`                                   | Reveal a hint, -25 points, once per round   |
| `next`                                   | New challenge, only once one is finished    |
| `as <1-99>`                              | Choose the participant (stdio only)         |
| `help`, `quit`                           | Show the commands, or end the session       |

Coordinates run from -10000 to 10000. Colours are yellow, blue, green, pink, orange, purple and gray. Text is 1 to 120 bytes and keeps every word as typed.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/whiteboard/core/main.roc
bash apps/whiteboard/program/build.sh
bash apps/whiteboard/web/build.sh
bash apps/whiteboard/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/whiteboard/app.toml` (`id = "whiteboard"`, `version = "0.1.0"`, `route = "/whiteboard"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/whiteboard-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (18 `expect` checks via `roc test pkgs/id/apps/whiteboard/core/main.roc`)
