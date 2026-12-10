# Codenames

A deterministic two-team word game for Plaza. Red and blue each have a spymaster and operatives. The spymaster gives a one-word clue and a count; operatives guess numbered words until they pass, run out of guesses, or uncover the opposing team, a neutral card, or the assassin.

Each board has 25 words: nine red agents, eight blue agents, seven neutral cards, and one assassin. The board key is committed with SHA-256 at setup. Spymasters see the key; operatives see only revealed cards. Records contain the commitment, revealed positions, and public journal, never the unrevealed key. The completed match can reveal the key.

Commands:

- `as red-spymaster|red-agent|blue-spymaster|blue-agent|spectator`
- `clue <word> <count>`
- `guess <1..25>`
- `end` to pass the remaining guesses
- `reveal` after the match ends

From `pkgs/id`, in the Roc toolchain environment:

```sh
roc test apps/codenames/program/main.roc
roc build apps/codenames/stdio/main.roc --target=x64musl --output=/tmp/codenames-stdio
```
