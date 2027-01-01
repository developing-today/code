# QR Code & D1 URI App (`qr`)

Pure multi-platform Roc app for ISO/IEC 18004 QR encoding/decoding (`packages/id-qr`) and canonical D1 portable URI validation (`core/App.roc`).

## Host & Manifest Contract

From `app.toml`:

- **App ID / Version / Route:** `qr` (`version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/qr`)
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default surface / Line mode:** `semantic`, `line_mode = true`
- **WASM bundle:** `web/qr-web.wasm`
- **Purity / Permissions:** `pure`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and includes 12 inline `expect` checks)

## Capabilities & Invariants

- **Default Initial State (`init`):** Pre-encodes the 101-char portable D1 object URI (`id://any/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f`) at QR `v5-M` (`37x37`, `Alphanumeric`), `format = "halfblock"`, `resolve_status = "idle"`.
- **ISO/IEC 18004 QR Engine:** Uses `packages/id-qr` (`Qr.encode`, `Qr.encode_d1_uri`, `Qr.decode_matrix`, `Qr.to_svg`, `Qr.to_halfblock`, `Qr.to_ascii`) with crispEdges SVG and escape-free halfblock/ASCII outputs.
- **D1 Canonical URI Validation (`validate_d1_uri`):**
  - Enforces exact lowercase `id://` scheme, valid lowercase resolver hint (`[a-z0-9.-]`, no leading/trailing `.` or `-`, no `..`), and `/graph/v2/` path prefix with `obj/<digest>`, `head/<digest>` (optional `/at/<digest>`), or `set/head/<digest>`, where `<digest>` is `raw-blake3-256.` + 64 lowercase hex chars (79 bytes).
  - Enforces canonical decimals (no leading zeros) on `/bytes/<start>[-<end>]` and `count=<n>` path segments.
  - Enforces uppercase hex percent-escapes that decode to valid UTF-8 and rejects percent-encoded unreserved URI bytes (`A-Z`, `a-z`, `0-9`, `-`, `.`, `_`, `~`) as `noncanonical_spelling`.
  - Allows only `via=<value>` query parameters (max 8 hints).
  - Requires portable identity (`id://any/...`) for `encode_d1` QR transport (`qr_form_requires_portable_identity`), stripping `?query` and `#fragment` from `qr_text` (uppercasing for `Alphanumeric` mode).
  - Exact rejection codes: `invalid_scheme_or_missing_authority`, `invalid_resolver_hint`, `invalid_percent_escape`, `noncanonical_spelling`, `undeclared_query_parameter`, `too_many_via_hints`, `noncanonical_decimal`, `qr_form_requires_portable_identity`, `too_long_for_carrier` (plus `empty_payload` on empty `encode`).
- **Resolution Collapse:** Unauthorized, lapsed, and invalid-URI resolutions all collapse byte-identically to `resolve_status = "unavailable"` (clearing `resolve_uri` and `last_error`).
- **Integrity:** Matrix corruption is detected via `Qr.decode_matrix` returning `ReedSolomonError` (or `InvalidMatrixSize` on an empty matrix).

## Commands

Command tokens are lowercased and a single leading `/` is stripped. Unknown commands increment `steps` and set `last_msg = "OK ev=<cmd>"`.

- `encode <text>` — Encode arbitrary text into QR at EC level `M` (`ERR empty_payload` if empty; `ERR too_long_for_carrier` on overflow).
- `encode_d1 <uri>` — Validate canonical D1 URI, require portable `id://any/...`, and encode via `Qr.encode_d1_uri` (uppercase Alphanumeric such as `v5-M` 101c `obj` or `v8-M` 185c pinned `head`, or Byte mode).
- `validate_d1 <uri>` — Validate canonical D1 URI syntax and portability without re-encoding.
- `decode_roundtrip` — Decode current `qr_modules` via `Qr.decode_matrix` (lowercasing ASCII into `last_canonical_uri` when `is_d1` is true).
- `corrupt_decode` — Flip the last module bit (`len - 1`) in a temporary copy (without mutating stored `qr_modules`) and run `Qr.decode_matrix` to verify `ReedSolomonError`.
- `format <svg|halfblock|ascii>` — Switch active display format (`ERR invalid_format=<val>` leaves format unchanged).
- `resolve <uri> <auth> <lapsed>` — Resolve D1 URI (`<auth>` and `<lapsed>` treat `"true"`, `"1"`, or `"yes"` case-insensitively as true); returns `available` only when `valid && auth && !lapsed`, otherwise byte-identical `unavailable`.
- `quit` — Set `last_msg = "BYE"`.
- `challenge` — Start the additive 6-round QR/D1 quiz (state in the `game : Str` field, empty while idle; idle view/stdio advertise `[Challenge]`): rounds cover the default 101-char D1 obj URI as v5-M 37x37 Alphanumeric, EC level `M`, uppercase Alphanumeric carrier text, portable `id://any/graph/v2/obj/...` authority, `raw-blake3-256.` + 64 lowercase hex (79 bytes) digest ids, and flipping the last module yielding `ReedSolomonError` (run 1 answers 1, 2, 3, 2, 1, 4). While a game is active only, `answer <n>`/bare `1`–`4`, `hint` (−25 once per round), `next` (mid-game skip costs 1 of 3 lives; after game over banks the score into a harder run with lives 3→2→1 and rotated choices), `help`, and `quit`/`challenge off` (exit to viewer) are intercepted; idle replies are untouched. Correct gains `100 * run + 25 * streak`, win is ≥4/6 with an S/A/B/C grade, running out of lives is `CHALLENGE LOSE`, last life shows `DANGER`, and HUD + `[Answer 1]…[Hint] [Next] [Help]` button row appear in `last_msg`, the semantic view (`Ui.actions` answer/hint/next/help), and `stdio_view`.

## Records, Snapshot & Restore

- `records` emits JSON with `app_id` (`"qr"`), `purity` (`"pure"`), `payload`, `is_d1`, `format`, `version`, `size`, `ec_level`, `mode`, `qr_text`, `d1_valid`, `d1_portable`, `d1_error`, `decoded`, `canonical_uri`, `last_error`, `resolve_status`, `resolve_uri`, `steps`, and `last_msg`.
- `snapshot` emits JSON (`"v": 1`, `"app": "qr"`) containing metadata fields (`payload`, `is_d1`, `format`, D1/decode/resolve state, `steps`, `last_msg`) without pre-rendered SVG/halfblock/ASCII strings or `qr_modules`.
- `restore` validates `"app" == "qr"` and non-empty `payload`, normalizes `format` (defaulting to `"halfblock"`), and re-encodes the matrix/renders via `apply_encode_payload`; malformed JSON, wrong `app`, empty `payload`, or failed re-encoding falls back to `init(0)`.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/qr/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/qr/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/qr/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/qr/stdio/build.sh
```

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `App.program` to the `roc-world` platform.
  - `web/main.roc` — binds `App.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/qr-web.wasm"`).
  - `stdio/main.roc` — binds `App.stdio_program` to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `core/App.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`core/App.roc:141-142`) returns `"{}"` unconditionally (`wants = |_model| "{}"`; verified by `expect` at line 1906), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T13:15:26Z` / `2027-01-01T07:15:26-06:00` (base `3f95dfa787f61912937943e3be3254c0829a618b`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T13:15:26Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                   | Verified source alignment                                                                                                                          |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "qr"`, `name = "QR Code & D1 URI"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`                      | Matches `records` `"app_id": "qr"` (`core/App.roc:1616-1620`) and directory `pkgs/id/apps/qr/`.                                                    |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                   | `program/main.roc:10` binds `App.program` (`core/App.roc:57-67`); `program/build.sh` builds the Wasm32 host bundle.                                |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/qr"`                                                                                                                           | `web/main.roc:10` binds `App.program` with `wasm_bundle = "web/qr-web.wasm"`; `web/build.sh` runs `wasm-opt`/`wasm-tools`.                         |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "semantic"`; `line_mode = true` | `stdio/main.roc:10` binds `App.stdio_program` (`core/App.roc:69-74`); `core/App.roc` has 2,123 lines and 12 inline `expect` checks (`L1890-2092`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                         | `wants =                                                                                                                                           | _model | "{}"` (`core/App.roc:141-142`, asserted at `L1906`) matches zero runtime capability requests. |
