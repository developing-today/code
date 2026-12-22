# Regex & Glob Tester

Test a regular expression or a file glob against sample text, see each match with its capture groups, and read a pattern back in plain words. `match ^(\w+)@(\w+)\.com$ sam@mail.com` finds one match at bytes 0-12, with group 1 `sam` at 0-3 and group 2 `mail` at 4-8. `glob *.roc main.roc main.rs` reports that `main.roc` matches and `main.rs` does not.

Enter `match`, a pattern and the text to search; the text is everything after the pattern, with runs of spaces read as one space. The first 10 matches are listed, each with its start and end byte offsets (counted from 0, end not included) and every capture group, or a note that a group did not take part. After an empty match the search moves on one byte. Enter `glob`, a pattern and up to 10 paths to see which ones match. Enter `explain` and a pattern for a plain-language breakdown of each element. The `example`, `help` and `reset` commands work across hosts.

Patterns support literal characters, `.`, `\d \D \w \W \s \S`, `\b \B`, `\n \t \r`, escaped punctuation, `[ ]` classes with ranges, `^` negation and `\d \w \s` inside them, `^` and `$` for the start and end of the text, capturing `( )` and non-capturing `(?: )` groups, `|`, and the repeats `* + ? {n} {n,} {n,m}` with a trailing `?` to repeat as few times as possible. Repeat counts go up to 100, groups up to 9 and nesting up to 20 deep. Commands split on spaces, so write `\s` for a space inside a pattern. Lookaround, back-references and flags are not supported. Problems are reported with the character where they start, such as `Pattern problem at character 1: This ( is never closed.`, and leave the last result in place.

Matching is leftmost-first, like JavaScript and Perl, and runs on UTF-8 bytes, so `.` matches one byte. A backtracking search that never revisits the same step at the same position keeps every pattern to at most the program length times the text length, so no pattern can hang the app.

In globs, `*` matches any characters except `/`, `?` matches one character except `/`, `**` matches across folders and `**/` matches zero or more whole folders. `[abc]`, `[a-z]` and `[!a-z]` match one listed or unlisted character, `{js,ts}` matches either word, and `\` makes the next character literal. A glob must match the whole path. A leading dot needs no special pattern. It makes no network requests.

## Platforms and verification

`app.toml` declares `route = "/regex-glob-test"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/regex-glob-test-web.wasm"`, `purity = "pure"`, and `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).

From this app's directory inside the pinned `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
