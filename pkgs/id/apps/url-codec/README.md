# URL and Percent-Encoding Workbench

Enter `encode a b&c` to percent-encode a URL component: every byte outside the RFC 3986 unreserved set (`A-Z a-z 0-9 - . _ ~`) becomes `%XX` with uppercase hex, so `a b&c` encodes to `a%20b%26c` and `café` to `caf%C3%A9`. Enter `decode a%20b%26c` to reverse it; a `%` without two hex digits, or bytes that are not valid UTF-8, are a typed error rather than a guess. Enter `parse https://x.test/p?q=1#f` to split a URL into its five parts — scheme `https`, host `x.test`, path `/p`, query `q=1`, fragment `f` — with `(none)` for a missing query or fragment.

Enter `challenge` for arcade mode: five rounds (decode a path, decode a form query value where `+` means space, percent-encode reserved characters, spot a double-encoded value, and form-encode a query value, where both `+` and `%20` are accepted) answered with `answer <text>`. Each round allows 3 attempts scoring 100/60/30, plus a +10 streak bonus for consecutive correct rounds; `hint` costs 25 once per round and `next` advances after a round resolves. Reaching 300 points wins with a grade (S/A/B/C); finishing round 5 below 300 loses. Leave with `challenge off` or `lab`. Challenge state is stored in the snapshot and restored exactly, while older snapshots restore with the challenge off.

## Hosts and checks

Use `example` to try it and `reset` to start over. Declared in `app.toml` (`id = "url-codec"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/url-codec`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/url-codec-web.wasm"`, `purity = "pure"`, `permissions = []`), all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) run the same pure Roc program (`wants = |_model| "{}"`, 37 inline `expect` tests in `core/App.roc`) and request no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
