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

`play` starts a six-round copy-the-target challenge over the board's own commands. Each round's `GOAL:` line names a target arrangement (the exact pieces rotate through three variants picked by the seed and run count, so they cannot be memorised between runs); build it with the usual `note`/`frame`/`link`/`move`/`lock`/`vote` commands, then `check` (aliases `answer`, `guess`) to have it judged. Only elements placed since the round began count, so an answer already sitting on the board does not clear the round. The rounds escalate from a single note through linking, framing, locking/voting and moving to a finale combining all of them.

You have 3 tries per round and 3 lives at level 1: a failed `check` lists what is missing and spends a try, and running out of tries costs a life (the view's `DANGER:` line warns on your last try and last life). Clearing a round scores 100-350 base points by round, +20 per unused try (capped) and +25 per streak step; `hint` costs 15 points at level 1 (more at higher levels), at most two per round, and gets more specific the second time you ask. `next` advances a cleared round -- after round 6 it shows the win banner and an S-F grade -- and `quit` abandons the run, also graded. Losing your last life ends the challenge with a lose banner and grade.

There is no free reset: `play` during a run is refused, and quitting or losing banks restart debt (50/75 points) that is charged to the next run's starting score whoever starts it. Winning clears the debt and raises the level (fewer tries, then fewer lives, pricier hints); losing eases the retry (+1 life, +1 try) while the debt still applies.

The view's `Buttons:` row is state-aware and every label is a verbatim command: while playing it offers the exact next build step (with real element ids), `check`, `hint` while hints remain, `quit` and `help`; once a round is clear it offers `next`; otherwise `play`/`help`. Pressing the first button repeatedly wins a clean run, and pressing `check` repeatedly loses one. Fixed-arity commands reject extra words with an `ERROR:` and change nothing.

The challenge belongs to the participant who started it: only they can `check`, `hint`, `next` or `quit` it, but anyone may build on the board. It is local to this replica -- never an operation, so `ingest` and records sync the board, not the game -- and its state rides in the snapshot only once a challenge exists. With no challenge running, the board, records and snapshot are exactly as before, and a legacy snapshot restores with the challenge off. Snapshot challenge fields are additive (older strings still restore) and bounded to reachable state on restore, so a forged score/streak or a cleared flag with nothing built does not survive.

## Commands

| Command                                  | Effect                                                             |
| ---------------------------------------- | ------------------------------------------------------------------ |
| `note <x> <y> <color> <text>`            | Place a note                                                       |
| `frame <x> <y> <w> <h> <title>`          | Place a frame, 1 to 2000 units on each side                        |
| `link <from> <to> [label]`               | Link two notes or frames                                           |
| `move <id> <x> <y>`                      | Move a note or frame                                               |
| `edit <id> <text>`, `color <id> <color>` | Change the text or colour                                          |
| `delete <id>`                            | Delete an element, its links and its dots                          |
| `lock <id>`, `unlock <id>`               | Hold or release an element                                         |
| `vote <id>`                              | Put a dot on an element, or take it back                           |
| `cursor <x> <y>`                         | Share where you are pointing                                       |
| `ingest <clock> <author> <operation>`    | Take an operation from another replica                             |
| `play` / `challenge start`               | Start the six-round challenge                                      |
| `check` / `answer` / `guess`             | Judge the current challenge round                                  |
| `hint`                                   | Challenge hint, costs points (max 2/round)                         |
| `next`                                   | Advance a cleared challenge round                                  |
| `as <1-99>`                              | Choose the participant (stdio only)                                |
| `help`, `quit`                           | Show the commands; quit ends a running challenge, else the session |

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
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (25 `expect` checks via `roc test pkgs/id/apps/whiteboard/core/main.roc`)

## Host ABI & Platform Contracts

This app targets the three canonical Roc platform bindings documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig):

- **World platform (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) exporting `App.program` (`core/App.roc:106`) for the `roc-world` host contract (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `default_surface = "semantic"`, `line_mode = true`).
- **Web WASM adapter (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) exporting `App.program` (`core/App.roc:106`) for `roc-web-wasm` (`route = "/whiteboard"`, `mode = "adapter"`, `wasm_bundle = "web/whiteboard-web.wasm"`).
- **Stdio host (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exporting `App.stdio_program` (`core/App.roc:113`) for the native `x64musl` 3-callback `roc-stdio` host (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)); `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` share the same semantic surface.
- **Capabilities & purity**: `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:191-192` (`wants = |_model| "{}"`; no host capability requests) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
