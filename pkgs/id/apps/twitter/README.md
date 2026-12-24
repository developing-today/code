# Twitter / Microblog

Multi-platform Roc microblog feed with 280 Unicode scalar posts, replies, quotes, JSON-only polls, viewer petnames, and ATProto DID/handle verification (`core/App.roc`).

## Host & Manifest Contract

From `app.toml`:

- **Identity:** `id = "twitter"`, `name = "Microblog"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/twitter"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/twitter-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["feed", "stream.post"]`
- **Wants & tests:** `wants = |_model| "{"v":1,"subscribe":["feed"],"requests":[]}"` in `core/App.roc` (subscribes to `"feed"`; emits no `"stream.post"` requests; covered by 3 inline `expect` tests)
- **Adapter build outputs:** `program/twitter.wasm`, `web/twitter-web.wasm`, and `stdio/twitter-stdio`

## Capabilities & Implementation Notes

- **Posts, Replies & Quotes:** Enforces a `<= 280` Unicode scalar cap (`outcome = "refused-oversize"` above 280, `"bad_args"` when empty, `"posted"` on success). Empty `id` auto-generates `tw-<seq>` and empty `author` defaults to `"anon"`. Quote posts store `quote_of` (no source digest is stored).
- **Polls (JSON-only in-memory):** `kind = "poll"` and `kind = "vote"` update `model.polls` via JSON commands (`outcome = "poll-created"` / `"voted"`), but polls are not currently exposed in `roc-stdio` line commands, rendered in `view`, or serialized in `records` / `snapshot` / `restore` (`restore` resets `polls` to `[]`).
- **Viewer Petnames:** Per-`(viewer, target_did)` overrides (`outcome = "petname-set"`, `"bad_args"` if `target_did` or `petname` is empty; empty `viewer` defaults to `"guest"`). Semantic `view` resolves displayed author names for viewer `"guest"`.
- **ATProto DID/Handle Verification:** Requires `did:` prefix and `sig_valid = true` (`outcome = "atproto-rejected"` otherwise) and strictly increasing `rev` when updating an existing DID (`outcome = "atproto-non-monotonic-rev"` when `rev <= prev_rev` and `prev_rev > 0`; `"atproto-verified"` on success).
- **Semantic UI & Stdio:** Renders Semantic JSON v1 (`Ui.render_json`) with a compose form, timeline cards, verified DID list, and status bar, plus an escape-free `roc-stdio` line CLI.

## Commands

### World / Web (`program.update`)

Every call increments `events` and records `last_participant` and `last_payload`; `pid == 0` returns immediately without applying commands. For `pid != 0`, `update` tries JSON decoding first and falls back to line commands on non-JSON input:

- `{"kind":"post"|"reply"|"quote","id":"<opt>","author":"<opt>","body":"<text>","reply_to":"<opt>","quote_of":"<opt>"}`
- `{"kind":"poll","question":"<text>","options":["<label>",...]}` (assigns `poll-<n>`)
- `{"kind":"vote","poll_id":"<id>","option":<0-based-u64>}`
- `{"kind":"petname","viewer":"<opt>","target_did":"<did>","petname":"<name>"}`
- `{"kind":"verify_did"|"atproto_verify","did":"<did>","handle":"<handle>","rev":<u64>,"sig_valid":<bool>}`

### Escape-Free `roc-stdio` Line CLI (`stdio_program`)

Initial reply is `READY twitter posts=0`:

- `post <text>` — Post as `"guest"` (`POSTED outcome=<outcome> count=<n>`).
- `reply <id> <text>` — Reply to `<id>` as `"guest"` (`REPLIED target=<id> outcome=<outcome>`).
- `quote <id> <text>` — Quote `<id>` as `"guest"` (`QUOTED target=<id> outcome=<outcome>`).
- `petname <did> <name>` — Set petname for viewer `"guest"` (`PETNAME did=<did> name=<name>`).
- `verify <did> <handle>` — Verify DID at `rev = 1`, `sig_valid = true` (`VERIFIED did=<did> handle=<handle> outcome=<outcome>`).
- `timeline` / `list` — Summary counts (`TIMELINE posts=<n> identities=<n>`).
- `help` — Print command summary.
- `quit` — Set `outcome = "quit"` and emit `BYE`.
- Unknown commands emit `ERR: unknown_command`.

## Records, Snapshot & Restore

- `records` emits `{"app_id":"twitter","events":<u64>,"last_participant":<u64>,"last_payload":<str>,"outcome":<str>,"posts":[...],"petnames":[...],"identities":[...]}`.
- `snapshot` emits versioned JSON `{"v":"TW1","events":<u64>,"lp":<u64>,"pl":<str>,"outcome":<str>,"posts":[...],"petnames":[...],"identities":[...]}`.
- `restore` validates `"v" == "TW1"` and reconstructs `posts`, `petnames`, `identities`, and counters (with `polls: []` and `stdio_reply: "READY twitter"`); malformed JSON or wrong version falls back to `init(0)`.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/twitter/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/twitter/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/twitter/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/twitter/stdio/build.sh
```
