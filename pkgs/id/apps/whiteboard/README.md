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

## Challenge mode

`play` starts a six-round copy-the-target challenge over the board's own commands. Each round names a target arrangement; build it with the usual `note`/`frame`/`link`/`move`/`lock`/`vote` commands, then `check` (aliases `answer`, `guess`) to have it judged. Only elements placed since the round began count, so an answer already sitting on the board does not clear the round.

| Round | Target |
| ----- | ------ |
| 1 | A new yellow note saying `sprint` |
| 2 | A new blue note `idea` and green note `plan`, linked |
| 3 | A new frame `Goals` at least 20x10, with a pink note `task` inside it |
| 4 | A new orange note `urgent`, locked, with a dot on it |
| 5 | A new purple note `review`, moved to exactly 30,40 |
| 6 | Finale: a frame `Finale` at least 10x5 holding purple `ship` and yellow `done` notes, linked, a dot on `ship`, `done` locked |

You have 3 tries per round and 3 lives: a failed `check` lists what is missing and spends a try, and running out of tries costs a life (the view warns `DANGER` on your last try and last life). Clearing a round scores 100-350 base points by round, +20 per unused try and +25 per streak step; `hint` costs 15 points and gets more specific the second time you ask in a round. `next` advances a cleared round -- after round 6 it shows the win banner and a grade (S/A/B/C/D) -- and `quit` abandons the run. Losing your last life ends the challenge with a lose banner. The view always shows the button row `[Play] [Check] [Hint] [Next] [Quit]`.

The challenge belongs to the participant who started it: only they can `check`, `hint`, `next` or `quit` it, but anyone may build on the board. It is local to this replica -- never an operation, so `ingest` and records sync the board, not the game -- and its state rides in the snapshot only once a challenge exists. With no challenge running, the board, records and snapshot are exactly as before, and a legacy snapshot restores with the challenge off.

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
| `play` / `challenge start`               | Start the six-round challenge               |
| `check` / `answer` / `guess`             | Judge the current challenge round           |
| `hint`                                   | Challenge hint, costs 15 points             |
| `next`                                   | Advance a cleared challenge round           |
| `as <1-99>`                              | Choose the participant (stdio only)         |
| `help`, `quit`                           | Show the commands; quit ends a running challenge, else the session       |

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

- **Manifest:** `pkgs/id/apps/whiteboard/app.toml` (`id = "whiteboard"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/whiteboard"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/whiteboard-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (19 `expect` checks via `roc test pkgs/id/apps/whiteboard/core/main.roc`)
