# Twitter / Microblog

Multi-platform Roc microblog feed with 280 Unicode scalar posts, replies, quotes, JSON-only polls, viewer petnames, and ATProto DID/handle verification (`core/App.roc`).

## Host & Manifest Contract

From `app.toml`:

- **Identity:** `id = "twitter"`, `name = "Microblog"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/twitter"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/twitter-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["feed", "stream.post"]`
- **Wants & tests:** `wants = |_model| "{"v":1,"subscribe":["feed"],"requests":[]}"` in `core/App.roc` (subscribes to `"feed"`; emits no `"stream.post"` requests; covered by 7 inline `expect` tests (including challenge win/lose to completion, hint, `next` banking, and snapshot round-trip / legacy restore))
- **Adapter build outputs:** `program/twitter.wasm`, `web/twitter-web.wasm`, and `stdio/twitter-stdio`

## Capabilities & Implementation Notes

- **Posts, Replies & Quotes:** Enforces a `<= 280` Unicode scalar cap (`outcome = "refused-oversize"` above 280, `"bad_args"` when empty, `"posted"` on success). Empty `id` auto-generates `tw-<seq>` and empty `author` defaults to `"anon"`. Quote posts store `quote_of` (no source digest is stored).
- **Polls (JSON-only in-memory):** `kind = "poll"` and `kind = "vote"` update `model.polls` via JSON commands (`outcome = "poll-created"` / `"voted"`), but polls are not currently exposed in `roc-stdio` line commands, rendered in `view`, or serialized in `records` / `snapshot` / `restore` (`restore` resets `polls` to `[]`).
- **Viewer Petnames:** Per-`(viewer, target_did)` overrides (`outcome = "petname-set"`, `"bad_args"` if `target_did` or `petname` is empty; empty `viewer` defaults to `"guest"`). Semantic `view` resolves displayed author names for viewer `"guest"`.
- **ATProto DID/Handle Verification:** Requires `did:` prefix and `sig_valid = true` (`outcome = "atproto-rejected"` otherwise) and strictly increasing `rev` when updating an existing DID (`outcome = "atproto-non-monotonic-rev"` when `rev <= prev_rev` and `prev_rev > 0`; `"atproto-verified"` on success).
- **Semantic UI & Stdio:** Renders Semantic JSON v1 (`Ui.render_json`) with a compose form, timeline cards, verified DID list, and status bar, plus an escape-free `roc-stdio` line CLI. During a challenge run the view shows the HUD and declares the button row `[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]` (also form buttons/actions), so the host default-controls deck and text input drive the same commands; when idle it advertises `[Challenge]`.
- **Challenge mode:** `challenge` starts a 6-round escalating quiz about this app's own commands and behaviour (the 280-scalar cap, `tw-<seq>` ids, the `did:` prefix rule, `poll-<n>` ids, non-monotonic rev outcomes, snapshot/restore of polls). Answer with `answer <n>` or a bare `1`-`4`; `hint` costs 25 points once per round; a wrong answer costs 1 of 3 lives and advances; correct answers score 100/150/200/250/300/400 plus a 25-per-streak bonus. Win with at least 4/6 for an S/A/B/C grade; the HUD warns `DANGER: last life!` at 1 life. After game over, `next` banks your score into a harder run (level+1: +50 points per question, answer positions rotated); `challenge off` or `quit` exits. Existing posts/petnames/identities are untouched by play. Idle records/snapshots stay byte-identical to the pre-existing format and legacy snapshots restore exactly.

## Commands

### World / Web (`program.update`)

Every call increments `events` and records `last_participant` and `last_payload`; `pid == 0` returns immediately without applying commands. For `pid != 0`, `update` tries JSON decoding first and falls back to line commands on non-JSON input:

- `{"kind":"post"|"reply"|"quote","id":"<opt>","author":"<opt>","body":"<text>","reply_to":"<opt>","quote_of":"<opt>"}`
- `{"kind":"poll","question":"<text>","options":["<label>",...]}` (assigns `poll-<n>`)
- `{"kind":"vote","poll_id":"<id>","option":<0-based-u64>}`
- `{"kind":"petname","viewer":"<opt>","target_did":"<did>","petname":"<name>"}`
- `{"kind":"verify_did"|"atproto_verify","did":"<did>","handle":"<handle>","rev":<u64>,"sig_valid":<bool>}`
- `{"kind":"challenge"|"hint"|"next"|"reset"}` (`{"kind":"challenge","arg":"off"}` exits), and `{"kind":"answer","answer":<1-4>}` (or `"n"`) — challenge mode (below)

### Escape-Free `roc-stdio` Line CLI (`stdio_program`)

Initial reply is `READY twitter posts=0`:

- `post <text>` — Post as `"guest"` (`POSTED outcome=<outcome> count=<n>`).
- `reply <id> <text>` — Reply to `<id>` as `"guest"` (`REPLIED target=<id> outcome=<outcome>`).
- `quote <id> <text>` — Quote `<id>` as `"guest"` (`QUOTED target=<id> outcome=<outcome>`).
- `petname <did> <name>` — Set petname for viewer `"guest"` (`PETNAME did=<did> name=<name>`).
- `verify <did> <handle>` — Verify DID at `rev = 1`, `sig_valid = true` (`VERIFIED did=<did> handle=<handle> outcome=<outcome>`).
- `timeline` / `list` — Summary counts (`TIMELINE posts=<n> identities=<n>`).
- `challenge` — Start the 6-round quiz (shows the HUD if a run is already in play).
- `answer <n>` / bare `1`-`4` — Answer the current question (wrong: −1 life, advance).
- `hint` — Show this round's hint, −25 points once per round.
- `next` — After game over, bank the score into a harder run.
- `challenge off` — Exit challenge mode (as does `quit` during a run).
- `reset` — Clear posts, identities and challenge state.
- `help` — Print command summary (including challenge rules).
- `quit` — Exit challenge mode if a run is active/over; otherwise set `outcome = "quit"` and emit `BYE`.
- Unknown commands emit `ERR: unknown_command`.

## Records, Snapshot & Restore

- `records` emits `{"app_id":"twitter","events":<u64>,"last_participant":<u64>,"last_payload":<str>,"outcome":<str>,"posts":[...],"petnames":[...],"identities":[...],"challenge":{...}}` — byte-identical to the pre-existing format while idle; once a run exists the challenge object gains a `"correct"` count.
- `snapshot` emits versioned JSON `{"v":"TW1","events":<u64>,"lp":<u64>,"pl":<str>,"outcome":<str>,"posts":[...],"petnames":[...],"identities":[...]}` — byte-identical to the legacy form while no challenge has started; once one has, additive flat `ch_set`/`ch_round`/`ch_score`/`ch_banked` (signed, as strings)/`ch_tries`/`ch_streak`/`ch_hint`/`ch_active`/`ch_correct`/`ch_over`/`ch_won`/`ch_msg`/`sr` fields encode the full challenge state.
- `restore` validates `"v" == "TW1"` and reconstructs `posts`, `petnames`, `identities`, and counters (with `polls: []`); legacy snapshots without `ch_*` fields restore unchanged with the challenge idle, challenge snapshots round-trip exactly, and malformed JSON or wrong version falls back to `init(0)`.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/twitter/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/twitter/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/twitter/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/twitter/stdio/build.sh
```
