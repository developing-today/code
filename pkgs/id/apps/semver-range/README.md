# SemVer Range Calculator

Check an ordered list of exact versions against a single range. The result
shows the highest match and a verdict for each input. Everything is evaluated
locally and the app requests no additional permissions.

```text
check ^1.2.3 -- 1.2.3 1.9.0 2.0.0
check ~1.2.3 -- 1.2.2 1.2.8 1.3.0
check 1.0 - 2.3 -- 1.0.0 2.3.9 2.4.0
```

The first command selects 1.9.0. The second selects 1.2.8. Use a space before
and after the hyphen in the third form. Single exact, caret, tilde, partial,
trailing wildcard, and hyphen ranges are supported. Compound ranges and
disjunctions are not supported. List 1–64 candidates in a command of up to
2048 UTF-8 bytes.

Use `save` to store up to five queries, `load 1` through `load 5` to run
one again, and `clear-saved` to clear them without losing the current result.
`reset` clears both, and `example` runs the first command above. A rejected
command preserves the previous successful results and saved queries. The
snapshot persists the query and saved entries, not transient error text.

```sh
cd pkgs/id
out=$(mktemp -d)
python3 scripts/roc-kit.py build apps/semver-range --target all --output "$out"
```

Declared in `app.toml` (`id = "semver-range"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/semver-range`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/semver-range-web.wasm"`, `purity = "pure"`, `permissions = []`), input is a line of text across all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc` returns `wants = |_model| "{}"` and includes 19 inline `expect` tests.
