# File Explorer

Multi-platform two-pane File Explorer composed with `id-layout` (`Layout.preset_side_panel` + `Layout.solve`). Declared in `app.toml` (`id = "file-explorer"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/file-explorer`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/file-explorer-web.wasm"`, `purity = "impure"`, `permissions = ["client.file.read"]`), it supports all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc` returns `wants = |_model| "{}"` and includes 18 inline `expect` tests.

## Features

- Composable two-pane layout (tree sidebar + preview pane) via `packages/id-layout`.
- Content-addressed ID store items with 64-hex BLAKE3 digests, tags, MIME types, sizes, and `open_with` dispatch (`.md`->`docs-viewer`, `.deck.md`->`decks`, `.png`->`image-viewer`, `.vtt`->`media-viewer`, `.sheet`->`sheets`, `.ipynb`->`notebook`, `.html`->`html-viewer`).
- Scoped local filesystem strictly gated behind explicit `client.file.read` grant (zero local files exposed by default; ungranted reads fail with `missing_file_read_grant`).
- Strict path traversal refusal rejecting `../`, `..`, `%2e%2e`, `%2E%2E`, leading `/`, `\`, and `escape-link` symlink escapes with `path_traversal_refused` and zero leaked bytes.
- Deterministic 6-round arcade challenge over the seeded store metadata (names/tags, MIME, sizes, `open_with`, combined metadata, traversal refusal), with a verbatim state-aware `Buttons:` row (every label is an exact accepted command; invalid/spent buttons are hidden) in the semantic view and terminal, and matching state-aware semantic actions.

## Commands

- `list`
- `select <name>`
- `read <path>`
- `grant client.file.read`
- `revoke`
- `tag <name> <tag>`
- `open <name>`
- `filter <tag>`
- `reset` / `clear`
- `help` / `usage`
- `quit` (`BYE` when no challenge is running; leaves the challenge otherwise, charged mid-run)
- `play` / `challenge`, `answer <n>` or bare `1`-`4`, `hint`, `next`, `restart` (challenge mode, below)

All commands enforce exact arity; junk input is a loud `ERROR` with zero state change.

## Challenge mode

Type `play` (or `challenge`) for six escalating multiple-choice rounds
drawn from the seeded store: (1) file names/tags, (2) MIME type,
(3) file sizes, (4) `open_with` dispatch (the `.deck.md` trap),
(5) combined tags/MIME/size, and (6) which read must still be refused
with `path_traversal_refused` after a grant. Answer with `answer <n>`
or a bare `1`-`4`. GOAL: clear all 6 rounds before lives run out.
A correct answer banks `75 + 25*round` plus 10 per current streak.
DANGER: a wrong answer costs 10 points (floor 0), resets the streak,
and costs a life (3 lives at level 1, 2 from level 2; a `DANGER: last
life` warning shows at one life); the round is retried. Hints are
capped at 3 staged hints per round and each adds escalating debt
(20/40/60); a fourth hint is a loud `ERROR` with zero state change.
Restarting, quitting, or resetting mid-run each add the same escalating
charge (50, then +25 per extra start), and debt survives
restart/quit/reset/snapshot-restore until a run finishes, when it is
deducted from the final score — revealed answers cannot be replayed
for a clean score, and no exit is a cheaper dodge than another.
Clearing round 6 wins (perfect score 1125) and escalates the next run
to the next level (2 lives); running out of lives loses, eases the
level back toward 1, and is capped at grade F. Grades run S-F
(S ≥ 1000, A ≥ 850, B ≥ 650, C ≥ 400, D ≥ 200, else F). `next` starts
the next run after a win/loss (and starts from idle), `restart` starts
over (charged mid-run), and `quit` leaves the challenge (charged
mid-run, campaign kept). Junk input — wrong arity, answers outside
1-4, `play`/`next`/`hint` in the wrong state — is a loud `ERROR` with
zero challenge/explorer change. The HUD (round/level/score/debt/lives/
streak/hints), GOAL/DANGER lines, and prompt appear during or after a
challenge; the `Buttons:` row is always shown and state-aware
(`[play] [list] [grant client.file.read] [help] [quit]` idle,
`[1] [2] [3] [4] [hint] [restart] [quit] [help]` in a round with
`[hint]` hidden once spent, `[next] [list] [quit] [help]` after a
win/loss). Explorer commands keep working during play, and the
challenge itself never reads files, changes the grant, selection,
filter, store, or last read — traversal and grant protections are
untouched. `reset`/`clear` restore explorer defaults but keep an
unsettled campaign's debt/level.

Snapshots stay backward compatible: for a pristine idle explorer the
snapshot and records are byte-identical to the legacy format (no
`challenge` key), and legacy `FE1` snapshots — including legacy
challenge objects without `debt`/`starts`/`level` — restore (debt 0,
level 1) and re-snapshot. A running/finished challenge, or an idle
campaign with unsettled debt, appends one `challenge` object
(`status`/`round`/`score`/`lives`/`streak`/`hints`/`debt`/`starts`/
`level`) to the snapshot and records; forged values outside the
reachable envelope (score > 1125, debt > 10000, inconsistent
status/lives/debt, …) restore as challenge-off, and restored
store/line counts, steps, and selection length are bounded.

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
