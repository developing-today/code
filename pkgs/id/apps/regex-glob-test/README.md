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

## Manifest & Adapters

`app.toml` declares app ID `regex-glob-test` (`version = "0.1.0"`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/regex-glob-test` (`mode = "adapter"`, `wasm_bundle = "web/regex-glob-test-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

Source layout: `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), `web/` (`main.roc`, `build.sh`), and `test-web.mjs`.

## Arcade pass (2026-12-24, lane TE)

`challenge` (or `next`) loads one of three rotating broken-pattern
rounds (email, hex colour, slug) with a suite defining the goal: fix
the starter with `set-pattern` until `run-suite` passes every case,
then challenge again for the next round. The view declares
`[Example] [Challenge] [Run-suite] [Presets] [History] [Help] [Reset]`
buttons and states the suite goal.
