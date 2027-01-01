# Regex & Glob Tester

Test a regular expression or a file glob against sample text, see each match with its capture groups, and read a pattern back in plain words. `match ^(\w+)@(\w+)\.com$ sam@mail.com` finds one match at bytes 0-12, with group 1 `sam` at 0-3 and group 2 `mail` at 4-8. `glob *.roc main.roc main.rs` reports that `main.roc` matches and `main.rs` does not.

Enter `match`, a pattern and the text to search; the text is everything after the pattern, with runs of spaces read as one space. The first 10 matches are listed, each with its start and end byte offsets (counted from 0, end not included) and every capture group, or a note that a group did not take part. After an empty match the search moves on one byte. Enter `glob`, a pattern and up to 10 paths to see which ones match. Enter `explain` and a pattern for a plain-language breakdown of each element. The `example`, `help` and `reset` commands work across hosts.

Patterns support literal characters, `.`, `\d \D \w \W \s \S`, `\b \B`, `\n \t \r`, escaped punctuation, `[ ]` classes with ranges, `^` negation and `\d \w \s` inside them, `^` and `$` for the start and end of the text, capturing `( )` and non-capturing `(?: )` groups, `|`, and the repeats `* + ? {n} {n,} {n,m}` with a trailing `?` to repeat as few times as possible. Repeat counts go up to 100, groups up to 9 and nesting up to 20 deep. Commands split on spaces, so write `\s` for a space inside a pattern. Lookaround, back-references and flags are not supported. Problems are reported with the character where they start, such as `Pattern problem at character 1: This ( is never closed.`, and leave the last result in place.

Matching is leftmost-first, like JavaScript and Perl, and runs on UTF-8 bytes, so `.` matches one byte. A backtracking search that never revisits the same step at the same position keeps every pattern to at most the program length times the text length, so no pattern can hang the app.

In globs, `*` matches any characters except `/`, `?` matches one character except `/`, `**` matches across folders and `**/` matches zero or more whole folders. `[abc]`, `[a-z]` and `[!a-z]` match one listed or unlisted character, `{js,ts}` matches either word, and `\` makes the next character literal. A glob must match the whole path. A leading dot needs no special pattern. It makes no network requests.

## Workbench, Test Suite & Workspace Commands

In addition to one-shot `match`, `glob`, and `explain`, `core/App.roc` implements a stateful workbench, regression suite, and workspace presets:

- **Workbench & replacement**: `set-pattern`, `set-glob`, `set-text`, `add-line`, `clear-text`, `run`, and `replace <tpl>`
- **Regression suite**: `expect-match`, `expect-no-match`, `clear-suite`, and `run-suite` (up to `24` suite cases)
- **Workspace presets & history**: `save`, `load`, `presets`, `unsave` (up to `16` saved presets), `history` (latest `16` workspace commands), `pin`, and `unpin`

Single-line commands are capped at `4096` UTF-8 bytes (`max_command_bytes = 4096`), and regex/glob patterns are capped at `160` UTF-8 bytes (`max_pattern_bytes = 160`).

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/regex-glob-test/app.toml` and verified against `core/App.roc` and the host adapters (see [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "regex-glob-test"`, `name = "Regex & Glob Tester"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/regex-glob-test"`), `wasm_bundle = "web/regex-glob-test-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:117` (99 inline `expect` tests).
- **Adapter Bindings & Layout:** `program/main.roc` and `web/main.roc` export `program = App.program`; `stdio/main.roc` exports `program = App.stdio_program`. Source layout covers `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), `web/` (`main.roc`, `build.sh`), and `test-web.mjs`.

Build and test commands (from repository root):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/regex-glob-test/core/main.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/regex-glob-test/program && ./build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/regex-glob-test/web && ./build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/regex-glob-test/stdio && ./build.sh'
```

## Arcade campaign

`challenge` starts a three-round campaign of broken starter patterns
(email, hex colour, slug — the seed rotates which round comes first, so
replays differ). Fix the starter with `set-pattern` until `run-suite`
passes every case. The view always shows `Goal:`, `Danger:`, score with
campaign grade, and a state-valid `Buttons: [...]` row whose lowercase
labels are the same commands the text box and terminal accept
(case-insensitively; `clue` aliases `hint`, `giveup` aliases `quit`).

During a round the suite is locked and one-shot tools (`match`, `glob`,
`explain`, `example`, `run`, `replace`, preset save/load/list, `history`,
`pin`/`unpin`/`unsave`) are locked too — presets and history could leak an
earlier solution — so there are no fake wins or free trials: each
`run-suite` spends one of 6/5/4 tries (rounds 1/2/3; one fewer from lap 2
on), `hint` spends a try and 15 points (two per round, locked on your last
try), and in-round `reset` restarts the starter for a try. Unpaid hint or
retry points become debt taken from the next win, so they are never free
at score 0, and used hints stay used across `reset`, `quit` and retries.
`next` only works after a win — no skipping — and banks `100 + 25` per try
left (minus any debt paid off); a clean campaign grades S. Running out of
tries loses the round; `reset` (or `challenge`) retries it for 50 points.
`quit` pauses without refunding tries, hints or debt, tools stay locked
while paused, and resuming restores the starter. Winning round 3 and
entering `next` starts a harder lap instead of an identical replay: lap 2
adds stricter cases, lap 3 admits plus/dot email local parts, uppercase
hex and digits in slugs, lap 4 admits subdomains, 8-digit hex and
underscore slug joins, and lap 5+ demands both twists — a memorised
earlier-lap pattern fails. Outside a campaign, `reset` clears only the
workbench and keeps presets, pin, seed, score, debt and campaign
progress; `reset now` and other extra-word forms are rejected without
changing anything, as are unknown and empty commands.

Snapshots keep the legacy plain-command and `id.workspace/v1` forms;
game state is additive fields (including `debt`) plus a checksum, and a
restored in-round or paused state must match the canonical round for its
seed/step/lap (fixed suite and subject, plausible tries, a won pattern
that really passes, a lost one that really fails) with scores under the
maximum reachable at that step/lap, so edited scores, suites or wins are
rejected even with a recomputed checksum. Legacy snapshots without game
fields restore exactly as before with game defaults, pre-debt snapshots
still verify (debt joins the checksum only when nonzero), and pre-twist
lap suites restore and upgrade on resume.

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (2,518 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`), and [`test-web.mjs`](test-web.mjs) at base commit `1642f2d48bf5` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "regex-glob-test"`, `name = "Regex & Glob Tester"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/regex-glob-test"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/regex-glob-test-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`core/App.roc:116-117`), with `App.program` (`21`), `App.stdio_program` (`28`), `title` / `app_id` (`97-98`), `layout` (`125-126`), `records` (`1880-1882`), `snapshot` (`2009`), `restore` (`2159`), and `99` inline `expect` checks (`2191-2515`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app regex-glob-test` alongside `roc test pkgs/id/apps/regex-glob-test/core/main.roc` and `node pkgs/id/apps/regex-glob-test/test-web.mjs`.
