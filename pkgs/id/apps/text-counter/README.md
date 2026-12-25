# Text Counter

Enter `count` followed by pasted text to see its word, character, sentence, paragraph, and line counts, reading time at 200 words per minute, speaking time at 150 words per minute, and the most frequent word. For example, `count The quick brown fox jumps over the lazy dog. The dog was not amused.` reports 14 words, 68 characters, 2 sentences, 1 paragraph, 1 line, a 4.2 second reading time at 200 wpm, a 5.6 second speaking time at 150 wpm, and "the" as the top word with 3 occurrences.

Word frequency lowercases ASCII letters (`A`–`Z`) and strips trailing ASCII punctuation (`.`, `,`, `!`, `?`, `;`, `:`), so "Dog." and "dog" count as the same word. Sentences are counted from tokens ending in `.`, `!`, or `?`. Characters count UTF-8 bytes across whitespace-separated tokens plus the single spaces between them. Inputs are capped at 4,000 UTF-8 bytes and multiline inputs are rejected, so each valid submission is one paragraph on one line. Invalid entries preserve the previous word list in state but clear the rendered output lines (`ok = False`) until the next valid command.

## Hosts and checks

Use `example` to try it, `help` to show usage, and `reset` to start over. Each host uses the same pure Roc program and requests no permissions (`wants` returns `"{}"`). A host can save the snapshot string, which is `""` when empty or `"count "` followed by the single-space-joined tokens (`restore` replays strings starting with `"count "` and resets otherwise). Once a challenge has started, the snapshot instead encodes the full challenge state (set, round, score, banked score, tries, streak, hint/active/ok flags, any counted words, and the message) as a `challenge|...` string that `restore` parses back exactly; legacy `""` and `"count ..."` snapshots restore unchanged.

In `app.toml`, `text-counter` (`0.1.0`) is declared as a pure `roc-world` program (`source = "program/"`) with a web adapter at `/text-counter` (`wasm_bundle = "web/text-counter-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and 8 supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory (producing `program/text-counter.wasm`, `web/text-counter-web.wasm`, and `stdio/text-counter-stdio`).

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Challenge mode

The view always shows the button row `[Challenge] [Hint] [Next] [Example] [Help] [Reset]` and a HUD line with the goal, score, banked score, round, tries, and streak.

- `challenge` — start a fresh arcade run: 5 escalating rounds, each asking how many words, characters, or sentences are in a fixed text (counted with the same logic as the lab readout).
- `answer <n>` — guess the count. Each round allows 3 tries, scoring 100 points on the first try, 60 on the second, and 30 on the third, plus a streak bonus of 10 points per consecutive correct round already in the streak. The last try (and a final round still below the goal) raises a `DANGER` warning; running out of tries reveals the answer and moves on.
- `hint` — once per round, costs 25 points and gives a range the answer lies in plus a first counting step, without revealing the answer.
- `next` — after a set finishes, bank its score and start a harder set (three sets of texts, then the hardest repeats).

Reach the 300-point goal by the end of round 5 for the `WIN` banner; finishing round 5 below it shows the `LOSE` banner. Either way the final score earns a grade: S at 500+, A at 400+, B at 300+, C at 200+, and D below that. The lab `count` command keeps working alongside a challenge.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.
